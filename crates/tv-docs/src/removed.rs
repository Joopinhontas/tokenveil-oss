use crate::ooxml::package::{Relation, Target};

/// Something a masked copy does not have, because its content cannot be
/// searched. For the person who receives the copy; sorted and without repeats.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Removed {
    /// Title, author, company, dates and other file properties.
    Properties,
    /// Every picture is replaced by a grey area.
    Pictures,
    EmbeddedFiles,
    /// Links to other files, such as a template or another workbook.
    LinkedFiles,
    /// Pivot tables and their hidden copy of the data. Cell values stay.
    PivotTables,
    /// Data of other programs stored in the file.
    CustomData,
    /// Deleted or moved text of a tracked change that held a value.
    DeletedText,
    /// Formulas that held a value: their last result stays.
    Formulas,
    Macros,
    Signature,
    /// Optional features of recent Office versions, such as sparklines.
    Extensions,
    Other,
}

impl Removed {
    /// What is lost with a relationship, if it deserves a mention.
    pub(crate) fn of_relation(relation: &Relation) -> Option<Self> {
        if matches!(relation.target, Target::External(_)) {
            return Some(Self::LinkedFiles);
        }
        Some(match relation.kind() {
            "core-properties" | "extended-properties" | "custom-properties" => Self::Properties,
            "thumbnail" => Self::Pictures,
            "oleObject" | "package" | "aFChunk" | "subDocument" | "control" => Self::EmbeddedFiles,
            "externalLink" | "connections" | "queryTable" => Self::LinkedFiles,
            "pivotTable"
            | "pivotCacheDefinition"
            | "pivotCacheRecords"
            | "slicer"
            | "slicerCache"
            | "timeline"
            | "timelineCache" => Self::PivotTables,
            "customXml" | "customXmlProps" | "xmlMaps" | "glossaryDocument" | "tags" => {
                Self::CustomData
            }
            "vbaProject" | "wordVbaData" | "attachedToolbars" => Self::Macros,
            "origin" | "signature" => Self::Signature,
            "image" | "audio" | "video" | "media" => Self::Pictures,
            // Rebuilt by Office, or without any effect on what is shown.
            "calcChain" | "printerSettings" | "webSettings" | "sheetMetadata" | "people"
            | "commentsIds" | "commentsExtensible" | "stylesWithEffects" | "font"
            | "diagramDrawing" | "changesInfo" | "revisionInfo" => return None,
            _ => Self::Other,
        })
    }
}
