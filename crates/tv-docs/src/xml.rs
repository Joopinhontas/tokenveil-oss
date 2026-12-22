//! A small XML tree. It exists because redaction must see through every
//! construct: text split over runs, unknown elements, attributes. A DOCTYPE
//! is refused, so there is no entity to expand and nothing to fetch.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::sync::Arc;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::{Damage, DocError, Excess, Limits};

/// Namespaces the crate acts on. Transitional and strict files use different
/// addresses for the same vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ns {
    None,
    /// WordprocessingML.
    Word,
    /// SpreadsheetML.
    Sheet,
    /// PresentationML.
    Slide,
    /// DrawingML, main vocabulary.
    Drawing,
    Chart,
    /// Relationship references (`r:id`, `r:embed`).
    Relation,
    Compatibility,
    Vml,
    Xml,
    Xmlns,
    Other,
}

impl Ns {
    fn of(uri: &str) -> Self {
        const OOXML: &str = "http://schemas.openxmlformats.org/";
        const STRICT: &str = "http://purl.oclc.org/ooxml/";
        if uri.is_empty() {
            return Ns::None;
        }
        if uri == "http://www.w3.org/XML/1998/namespace" {
            return Ns::Xml;
        }
        if uri == "urn:schemas-microsoft-com:vml" {
            return Ns::Vml;
        }
        let Some(path) = uri.strip_prefix(OOXML).or_else(|| uri.strip_prefix(STRICT)) else {
            return Ns::Other;
        };
        let mut parts = path.split('/').filter(|p| *p != "2006");
        match (parts.next(), parts.next()) {
            (Some("wordprocessingml"), Some("main")) => Ns::Word,
            (Some("spreadsheetml"), Some("main")) => Ns::Sheet,
            (Some("presentationml"), Some("main")) => Ns::Slide,
            (Some("drawingml"), Some("main")) => Ns::Drawing,
            (Some("drawingml"), Some("chart")) => Ns::Chart,
            (Some("officeDocument"), Some("relationships")) => Ns::Relation,
            (Some("markup-compatibility"), _) => Ns::Compatibility,
            _ => Ns::Other,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Attr {
    /// As written, with its prefix. Shared: a spreadsheet repeats a handful
    /// of names a million times.
    pub name: Arc<str>,
    pub ns: Ns,
    pub value: String,
}

impl Attr {
    pub fn local(&self) -> &str {
        local(&self.name)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Element {
    /// As written, with its prefix.
    pub name: Arc<str>,
    pub ns: Ns,
    pub attrs: Vec<Attr>,
    pub children: Vec<Node>,
}

#[derive(Debug, Clone)]
pub(crate) enum Node {
    Element(Element),
    Text(String),
}

pub(crate) fn local(name: &str) -> &str {
    name.split_once(':').map_or(name, |(_, local)| local)
}

impl Element {
    pub fn local(&self) -> &str {
        local(&self.name)
    }

    pub fn is(&self, ns: Ns, name: &str) -> bool {
        self.ns == ns && self.local() == name
    }

    /// Value of an attribute, whatever its prefix.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.ns != Ns::Xmlns && a.ns != Ns::Relation && a.local() == name)
            .map(|a| a.value.as_str())
    }

    /// Value of a reference to a relationship.
    pub fn relation(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.ns == Ns::Relation && a.local() == name)
            .map(|a| a.value.as_str())
    }

    pub fn set_attr(&mut self, name: &str, value: &str) {
        match self
            .attrs
            .iter_mut()
            .find(|a| a.ns != Ns::Xmlns && a.ns != Ns::Relation && a.local() == name)
        {
            Some(attr) => attr.value = value.to_owned(),
            None => self.attrs.push(Attr {
                name: name.into(),
                ns: Ns::None,
                value: value.to_owned(),
            }),
        }
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|node| match node {
            Node::Element(element) => Some(element),
            Node::Text(_) => None,
        })
    }

    pub fn elements_mut(&mut self) -> impl Iterator<Item = &mut Element> {
        self.children.iter_mut().filter_map(|node| match node {
            Node::Element(element) => Some(element),
            Node::Text(_) => None,
        })
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.local() == name)
    }

    pub fn child_mut(&mut self, name: &str) -> Option<&mut Element> {
        self.elements_mut().find(|e| e.local() == name)
    }

    /// Keeps the child elements `keep` accepts, and all texts.
    pub fn retain(&mut self, mut keep: impl FnMut(&Element) -> bool) {
        self.children.retain(|node| match node {
            Node::Element(element) => keep(element),
            Node::Text(_) => true,
        });
    }

    /// Own text, without the text of child elements.
    pub fn text(&self) -> String {
        self.children
            .iter()
            .filter_map(|node| match node {
                Node::Text(text) => Some(text.as_str()),
                Node::Element(_) => None,
            })
            .collect()
    }

    pub fn set_text(&mut self, text: &str) {
        self.children = vec![Node::Text(text.to_owned())];
    }

    /// A child with the prefix of this element.
    pub fn sibling_named(&self, name: &str) -> Element {
        let name = match self.name.split_once(':') {
            Some((prefix, _)) => format!("{prefix}:{name}").into(),
            None => name.into(),
        };
        Element {
            name,
            ns: self.ns,
            attrs: Vec::new(),
            children: Vec::new(),
        }
    }
}

/// The namespaces in force. A file can declare thousands of them and use them
/// in millions of names, so each prefix has its own pile.
#[derive(Default)]
struct Scopes {
    piles: HashMap<Arc<str>, Vec<Ns>>,
    /// Every declaration, with the depth of its element.
    declared: Vec<(Arc<str>, usize)>,
}

impl Scopes {
    fn declare(&mut self, prefix: Arc<str>, ns: Ns, depth: usize) {
        self.piles.entry(prefix.clone()).or_default().push(ns);
        self.declared.push((prefix, depth));
    }

    fn find(&self, prefix: &str) -> Ns {
        let pile = self.piles.get(prefix);
        pile.and_then(|pile| pile.last()).map_or(Ns::None, |ns| *ns)
    }

    /// Forgets what the element at this depth declared.
    fn leave(&mut self, depth: usize) {
        while let Some((prefix, _)) = self.declared.pop_if(|(_, at)| *at == depth) {
            if let Some(pile) = self.piles.get_mut(&prefix) {
                pile.pop();
            }
        }
    }
}

struct Parser<'l> {
    limits: &'l Limits,
    names: HashSet<Arc<str>>,
    scopes: Scopes,
    stack: Vec<Element>,
    /// Counted over all the parts of a package: they share the memory.
    nodes: &'l mut usize,
}

fn malformed<E>(_: E) -> DocError {
    // Parser errors quote the document: keep them out of messages and logs.
    DocError::Damaged(Damage::Xml)
}

/// Parses one part. Comments and processing instructions are dropped.
/// `nodes` is the running total for the document.
pub(crate) fn parse(bytes: &[u8], limits: &Limits, nodes: &mut usize) -> Result<Element, DocError> {
    let text = decode(bytes)?;
    let mut reader = Reader::from_str(&text);
    let mut parser = Parser {
        limits,
        names: HashSet::new(),
        scopes: Scopes::default(),
        stack: Vec::new(),
        nodes,
    };
    parser.scopes.declare("xml".into(), Ns::Xml, 0);
    let mut root = None;
    loop {
        match reader.read_event().map_err(malformed)? {
            Event::Start(start) => {
                if root.is_some() {
                    return Err(malformed(()));
                }
                parser.open(&start)?;
            }
            Event::Empty(start) => {
                if root.is_some() {
                    return Err(malformed(()));
                }
                parser.open(&start)?;
                root = parser.close()?;
            }
            Event::End(_) => root = parser.close()?,
            Event::Text(text) => parser.text(&text.xml10_content())?,
            Event::CData(text) => parser.text(&text.xml10_content())?,
            Event::GeneralRef(reference) => {
                let text = match reference.resolve_char_ref().map_err(malformed)? {
                    Some(c) => c.to_string(),
                    None => entity(&reference.xml10_content())
                        .ok_or_else(|| malformed(()))?
                        .to_owned(),
                };
                parser.text(&text)?;
            }
            Event::DocType(_) => return Err(DocError::Damaged(Damage::DocumentType)),
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) => {}
            Event::Eof => break,
        }
    }
    root.filter(|_| parser.stack.is_empty())
        .ok_or_else(|| malformed(()))
}

fn entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        _ => return None,
    })
}

fn decode(bytes: &[u8]) -> Result<Cow<'_, str>, DocError> {
    match encoding_rs::Encoding::for_bom(bytes) {
        Some((encoding, _)) => match encoding.decode_with_bom_removal(bytes) {
            (text, false) => Ok(text),
            (_, true) => Err(malformed(())),
        },
        None => std::str::from_utf8(bytes)
            .map(Cow::Borrowed)
            .map_err(malformed),
    }
}

impl Parser<'_> {
    fn count(&mut self) -> Result<(), DocError> {
        *self.nodes += 1;
        if *self.nodes > self.limits.xml_nodes {
            return Err(DocError::Limit(Excess::XmlElements));
        }
        Ok(())
    }

    fn name(&mut self, name: &str) -> Arc<str> {
        if let Some(known) = self.names.get(name) {
            return known.clone();
        }
        let name: Arc<str> = name.into();
        self.names.insert(name.clone());
        name
    }

    fn open(&mut self, start: &BytesStart<'_>) -> Result<(), DocError> {
        self.count()?;
        let depth = self.stack.len() + 1;
        if depth > self.limits.xml_depth {
            return Err(DocError::Limit(Excess::XmlDepth));
        }
        let mut attrs: Vec<Attr> = Vec::new();
        for attr in start.attributes() {
            let attr = attr.map_err(malformed)?;
            self.count()?;
            let name: &str = attr.key.as_ref();
            let value = attr
                .normalized_value_with(quick_xml::XmlVersion::Implicit1_0, 1, entity)
                .map_err(malformed)?
                .into_owned();
            let prefix = match name.split_once(':') {
                Some(("xmlns", prefix)) => Some(prefix),
                None if name == "xmlns" => Some(""),
                _ => None,
            };
            if let Some(prefix) = prefix {
                let prefix = self.name(prefix);
                self.scopes.declare(prefix, Ns::of(&value), depth);
            }
            attrs.push(Attr {
                name: self.name(name),
                ns: if prefix.is_some() {
                    Ns::Xmlns
                } else {
                    Ns::None
                },
                value,
            });
        }
        for attr in &mut attrs {
            if let (Ns::None, Some((prefix, _))) = (attr.ns, attr.name.split_once(':')) {
                attr.ns = self.scopes.find(prefix);
            }
        }
        let qname = start.name();
        let name: &str = qname.as_ref();
        let prefix = name.split_once(':').map_or("", |(prefix, _)| prefix);
        let element = Element {
            name: self.name(name),
            ns: self.scopes.find(prefix),
            attrs,
            children: Vec::new(),
        };
        self.stack.push(element);
        Ok(())
    }

    /// Attaches the element to its parent, or returns it when it is the root.
    fn close(&mut self) -> Result<Option<Element>, DocError> {
        let depth = self.stack.len();
        let element = self.stack.pop().ok_or_else(|| malformed(()))?;
        self.scopes.leave(depth);
        match self.stack.last_mut() {
            Some(parent) => {
                parent.children.push(Node::Element(element));
                Ok(None)
            }
            None => Ok(Some(element)),
        }
    }

    /// Adjacent texts are joined: a comment or a character reference must not
    /// split a value.
    fn text(&mut self, text: &str) -> Result<(), DocError> {
        let Some(parent) = self.stack.last_mut() else {
            return if text.trim().is_empty() {
                Ok(())
            } else {
                Err(malformed(()))
            };
        };
        if let Some(Node::Text(last)) = parent.children.last_mut() {
            last.push_str(text);
            return Ok(());
        }
        parent.children.push(Node::Text(text.to_owned()));
        self.count()
    }
}

/// Writes a part as UTF-8.
pub(crate) fn write(root: &Element) -> Vec<u8> {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
    write_element(root, &mut out);
    out.into_bytes()
}

fn write_element(element: &Element, out: &mut String) {
    out.push('<');
    out.push_str(&element.name);
    for attr in &element.attrs {
        let _ = write!(out, " {}=\"", attr.name);
        escape(&attr.value, true, out);
        out.push('"');
    }
    if loses_spaces(element) {
        out.push_str(" xml:space=\"preserve\"");
    }
    if element.children.is_empty() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for child in &element.children {
        match child {
            Node::Element(element) => write_element(element, out),
            Node::Text(text) => escape(text, false, out),
        }
    }
    let _ = write!(out, "</{}>", element.name);
}

/// Word and Excel trim the edges of a text that does not say otherwise.
fn loses_spaces(element: &Element) -> bool {
    matches!(element.ns, Ns::Word | Ns::Sheet)
        && matches!(element.local(), "t" | "delText" | "instrText")
        && !element.attrs.iter().any(|a| a.ns == Ns::Xml)
        && element.children.iter().any(|node| match node {
            Node::Text(text) => text.trim().len() != text.len(),
            Node::Element(_) => false,
        })
}

fn escape(text: &str, attribute: bool, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\r' => out.push_str("&#13;"),
            '\n' | '\t' if attribute => {
                let _ = write!(out, "&#{};", c as u32);
            }
            // A restored value may hold a character XML cannot carry.
            '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
}
