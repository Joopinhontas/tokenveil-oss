//! Edits one setting at a time and leaves every other byte alone, comments included.

use jsonc_parser::cst::{CstInputValue, CstObject, CstRootNode};
use jsonc_parser::ParseOptions;
use serde_json::Value;
use toml_edit::{DocumentMut, Item, Table, TableLike};

/// Path to a setting, outermost name first.
pub(crate) type Path<'a> = [&'a str];

/// The setting cannot be reached because something on its path is not a table.
pub(crate) struct NotATable;

pub(crate) enum Document {
    Json(CstRootNode),
    Toml(Box<DocumentMut>),
}

impl Document {
    pub(crate) fn json(text: &str) -> Option<Self> {
        let text = if text.trim().is_empty() { "{}\n" } else { text };
        let root = CstRootNode::parse(text, &ParseOptions::default()).ok()?;
        root.object_value().map(|_| Self::Json(root))
    }

    pub(crate) fn toml(text: &str) -> Option<Self> {
        text.parse().ok().map(|toml| Self::Toml(Box::new(toml)))
    }

    pub(crate) fn text(&self) -> String {
        match self {
            Self::Json(root) => root.to_string(),
            Self::Toml(toml) => toml.to_string(),
        }
    }

    pub(crate) fn get(&self, path: &Path) -> Option<Value> {
        let (name, parents) = path.split_last()?;
        match self {
            Self::Json(root) => {
                let mut object = root.object_value()?;
                for parent in parents {
                    object = object.object_value(parent)?;
                }
                object.get(name)?.value()?.to_serde_value()
            }
            Self::Toml(toml) => {
                let mut table: &dyn TableLike = toml.as_table();
                for parent in parents {
                    table = table.get(parent)?.as_table_like()?;
                }
                from_toml(table.get(name)?)
            }
        }
    }

    pub(crate) fn set(&mut self, path: &Path, value: &Value) -> Result<(), NotATable> {
        let (name, parents) = path.split_last().ok_or(NotATable)?;
        match self {
            Self::Json(root) => {
                let mut object = root.object_value().ok_or(NotATable)?;
                for parent in parents {
                    object = object.object_value_or_create(parent).ok_or(NotATable)?;
                }
                match object.get(name) {
                    Some(property) => property.set_value(to_json(value)),
                    None => {
                        object.append(name, to_json(value));
                    }
                }
            }
            Self::Toml(toml) => {
                let mut table: &mut dyn TableLike = toml.as_table_mut();
                for parent in parents {
                    let item = table.entry(parent).or_insert_with(|| {
                        let mut new = Table::new();
                        // Prints no header of its own unless it ends up holding a value.
                        new.set_implicit(true);
                        Item::Table(new)
                    });
                    table = item.as_table_like_mut().ok_or(NotATable)?;
                }
                let new = to_toml(value);
                match table.get_mut(name).and_then(Item::as_value_mut) {
                    Some(old) => {
                        let decor = old.decor().clone();
                        *old = new;
                        *old.decor_mut() = decor;
                    }
                    None => {
                        table.insert(name, Item::Value(new));
                    }
                }
            }
        }
        Ok(())
    }

    /// Removes a setting, then the tables this leaves empty.
    pub(crate) fn remove(&mut self, path: &Path) {
        let Some((name, parents)) = path.split_last() else {
            return;
        };
        let emptied = match self {
            Self::Json(root) => {
                let mut object = root.object_value();
                for parent in parents {
                    object = object.and_then(|object| object.object_value(parent));
                }
                object.is_some_and(|object| remove_json(&object, name))
            }
            Self::Toml(toml) => {
                let mut table: Option<&mut dyn TableLike> = Some(toml.as_table_mut());
                for parent in parents {
                    table = table
                        .and_then(|table| table.get_mut(parent))
                        .and_then(Item::as_table_like_mut);
                }
                table.is_some_and(|table| table.remove(name).is_some() && table.is_empty())
            }
        };
        if emptied && !parents.is_empty() {
            self.remove(parents);
        }
    }
}

fn remove_json(object: &CstObject, name: &str) -> bool {
    let Some(property) = object.get(name) else {
        return false;
    };
    property.remove();
    object.properties().is_empty()
}

fn to_json(value: &Value) -> CstInputValue {
    match value {
        Value::Null => CstInputValue::Null,
        Value::Bool(flag) => CstInputValue::Bool(*flag),
        Value::Number(number) => CstInputValue::Number(number.to_string()),
        Value::String(text) => CstInputValue::String(text.clone()),
        Value::Array(items) => CstInputValue::Array(items.iter().map(to_json).collect()),
        Value::Object(fields) => CstInputValue::Object(
            fields
                .iter()
                .map(|(name, value)| (name.clone(), to_json(value)))
                .collect(),
        ),
    }
}

fn to_toml(value: &Value) -> toml_edit::Value {
    match value {
        Value::Bool(flag) => (*flag).into(),
        Value::Number(number) => match number.as_i64() {
            Some(integer) => integer.into(),
            None => number.as_f64().unwrap_or_default().into(),
        },
        Value::String(text) => text.as_str().into(),
        Value::Array(items) => items
            .iter()
            .map(to_toml)
            .collect::<toml_edit::Array>()
            .into(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| (name.as_str(), to_toml(value)))
            .collect::<toml_edit::InlineTable>()
            .into(),
        Value::Null => "".into(),
    }
}

fn from_toml(item: &Item) -> Option<Value> {
    if let Some(table) = item.as_table_like() {
        return table
            .iter()
            .map(|(name, item)| Some((name.to_owned(), from_toml(item)?)))
            .collect::<Option<serde_json::Map<_, _>>>()
            .map(Value::Object);
    }
    match item.as_value()? {
        toml_edit::Value::Boolean(flag) => Some((*flag.value()).into()),
        toml_edit::Value::Integer(number) => Some((*number.value()).into()),
        toml_edit::Value::Float(number) => Some((*number.value()).into()),
        toml_edit::Value::String(text) => Some(text.value().as_str().into()),
        toml_edit::Value::Array(items) => items
            .iter()
            .map(|value| from_toml(&Item::Value(value.clone())))
            .collect::<Option<Vec<_>>>()
            .map(Value::Array),
        other => Some(other.to_string().trim().into()),
    }
}
