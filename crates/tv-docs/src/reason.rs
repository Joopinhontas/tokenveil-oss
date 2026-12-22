//! What exactly is wrong with a file. Closed lists and not free text: an
//! error of the reader reaches the user and the log, and must have no room
//! for a word of the document, whoever wrote the code that fails and whatever
//! the isolated reader answers.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Damage {
    #[error("invalid archive")]
    Archive,
    #[error("a part appears twice")]
    PartTwice,
    #[error("a part has an invalid name")]
    PartName,
    #[error("a part cannot be unpacked")]
    PartUnreadable,
    #[error("a part is missing")]
    PartMissing,
    #[error("the main part is missing")]
    MainMissing,
    #[error("this is not an Office file")]
    NotOffice,
    #[error("the content does not match the file name")]
    OtherFormat,
    #[error("a link leaves the file")]
    LinkOutside,
    #[error("a relationship appears twice")]
    RelationTwice,
    #[error("invalid XML")]
    Xml,
    #[error("a document type is declared")]
    DocumentType,
    #[error("the picture cannot be read")]
    Picture,
    #[error("invalid PDF")]
    Pdf,
    #[error("the PDF cannot be interpreted")]
    PdfContent,
    #[error("the PDF has no page")]
    NoPage,
    #[error("the page cannot be rendered")]
    Render,
    #[error("this is not a text file")]
    NotText,
    #[error("the copy cannot be written")]
    Writing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Excess {
    #[error("memory")]
    Memory,
    #[error("processing time")]
    Time,
    #[error("number of parts")]
    Parts,
    #[error("unpacked size")]
    Unpacked,
    #[error("number of XML elements")]
    XmlElements,
    #[error("depth of XML elements")]
    XmlDepth,
    #[error("amount of text")]
    Text,
    #[error("number of pages")]
    Pages,
    #[error("pages that need text recognition")]
    OcrPages,
    #[error("size of the picture")]
    Pixels,
    #[error("number of values in the session")]
    Values,
}

/// What went wrong with the isolated reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    #[error("the reader cannot be started")]
    Start,
    #[error("the reader sent no reply")]
    NoReply,
    #[error("the reader sent an invalid reply")]
    BadReply,
}

/// Where a masked copy would still hold a value.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Error, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    #[error("its text")]
    Text,
    #[error("a header or a footer")]
    Header,
    #[error("a comment or a note")]
    Comment,
    #[error("a sheet or a table")]
    Sheet,
    #[error("a slide")]
    Slide,
    #[error("the master of its slides")]
    Master,
    #[error("a drawing or a chart")]
    Drawing,
    #[error("the name of a style")]
    Style,
    #[error("its settings")]
    Settings,
    #[error("a part that cannot be searched")]
    Other,
}

impl Place {
    /// From the kind of a part of an Office file.
    pub(crate) fn of_part(kind: &str) -> Self {
        match kind {
            "header" | "footer" => Self::Header,
            "comments" | "commentsExtended" | "threadedComment" | "footnotes" | "endnotes"
            | "notesSlide" | "person" | "authors" | "commentAuthors" => Self::Comment,
            "worksheet" | "chartsheet" | "table" | "sharedStrings" => Self::Sheet,
            "slide" => Self::Slide,
            "slideMaster" | "slideLayout" | "notesMaster" | "handoutMaster" => Self::Master,
            "chart" | "chartUserShapes" | "chartStyle" | "chartColorStyle" | "drawing"
            | "vmlDrawing" | "diagramData" | "diagramLayout" | "diagramColors"
            | "diagramQuickStyle" => Self::Drawing,
            "styles" | "tableStyles" | "numbering" | "theme" | "fontTable" => Self::Style,
            "settings" | "presProps" | "viewProps" => Self::Settings,
            "officeDocument" => Self::Text,
            _ => Self::Other,
        }
    }
}
