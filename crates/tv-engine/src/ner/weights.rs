//! Takes the weights out of an ONNX file, so that the sessions of every thread
//! read one copy of them. A session made from the whole file keeps its own:
//! eight sessions of a 300 MB model took 2.5 GB.
//!
//! An ONNX file is a Protocol Buffers message. Only what leads to the weights
//! is read here, the rest is copied as it is.

use std::sync::Arc;

use ort::value::{DynValue, Tensor};

/// Weights smaller than this stay in the file: constants that ONNX Runtime
/// reads when it simplifies the graph.
const LEAST: usize = 1024;

/// Numbers of the fields, from `onnx.proto`.
const MODEL_GRAPH: u64 = 7;
const GRAPH_WEIGHTS: u64 = 5;
const DIMENSIONS: u64 = 1;
const TYPE: u64 = 2;
const NAME: u64 = 8;
const BYTES: u64 = 9;
const ELSEWHERE: u64 = 13;
const PLACE: u64 = 14;

const FLOAT: u64 = 1;
const UINT8: u64 = 2;
const INT8: u64 = 3;

pub(super) struct Weights {
    /// The model without its weights.
    pub(super) graph: Vec<u8>,
    pub(super) values: Vec<(String, Arc<DynValue>)>,
}

/// `None` when the file is not what this version expects: its checksum is
/// known, so that never happens to a user.
pub(super) fn split(file: &[u8]) -> Option<Weights> {
    let mut weights = Weights {
        graph: Vec::new(),
        values: Vec::new(),
    };
    let mut model = Vec::new();
    for field in Fields(file) {
        let field = field?;
        match field.content {
            Content::Bytes(graph) if field.number == MODEL_GRAPH => {
                let mut kept = Vec::new();
                for field in Fields(graph) {
                    let field = field?;
                    match field.content {
                        Content::Bytes(tensor) if field.number == GRAPH_WEIGHTS => {
                            let outside = take(tensor, &mut weights.values)?;
                            write(
                                &mut kept,
                                GRAPH_WEIGHTS,
                                outside.as_deref().unwrap_or(tensor),
                            );
                        }
                        _ => kept.extend_from_slice(field.whole),
                    }
                }
                write(&mut model, MODEL_GRAPH, &kept);
            }
            _ => model.extend_from_slice(field.whole),
        }
    }
    weights.graph = model;
    Some(weights)
}

/// Moves one tensor to `values` when it is large, and returns what replaces
/// it in the graph.
fn take(tensor: &[u8], values: &mut Vec<(String, Arc<DynValue>)>) -> Option<Option<Vec<u8>>> {
    let (mut shape, mut kind, mut name, mut bytes) = (Vec::new(), 0, "", None);
    let mut kept = Vec::new();
    for field in Fields(tensor) {
        let field = field?;
        match (field.number, field.content) {
            (DIMENSIONS, Content::Number(size)) => shape.push(size),
            (DIMENSIONS, Content::Bytes(mut sizes)) => {
                while !sizes.is_empty() {
                    shape.push(number(&mut sizes)?);
                }
            }
            (TYPE, Content::Number(value)) => kind = value,
            (NAME, Content::Bytes(value)) => name = std::str::from_utf8(value).ok()?,
            (BYTES, Content::Bytes(value)) => {
                bytes = Some(value);
                continue;
            }
            _ => {}
        }
        kept.extend_from_slice(field.whole);
    }
    let Some(bytes) = bytes.filter(|bytes| bytes.len() >= LEAST) else {
        return Some(None);
    };
    let shape: Vec<usize> = shape
        .into_iter()
        .map(usize::try_from)
        .collect::<Result<_, _>>()
        .ok()?;
    let value = match kind {
        FLOAT => {
            let (numbers, _) = bytes.as_chunks::<4>();
            let numbers: Vec<f32> = numbers.iter().map(|b| f32::from_le_bytes(*b)).collect();
            Tensor::from_array((shape, numbers)).ok()?.into_dyn()
        }
        UINT8 => Tensor::from_array((shape, bytes.to_vec())).ok()?.into_dyn(),
        INT8 => {
            let numbers: Vec<i8> = bytes.iter().map(|b| b.cast_signed()).collect();
            Tensor::from_array((shape, numbers)).ok()?.into_dyn()
        }
        _ => return Some(None),
    };
    let mut place = Vec::new();
    write(&mut place, 1, b"location");
    write(&mut place, 2, b"memory");
    write(&mut kept, ELSEWHERE, &place);
    put(&mut kept, PLACE << 3);
    put(&mut kept, 1);
    values.push((name.to_owned(), Arc::new(value)));
    Some(Some(kept))
}

struct Field<'a> {
    number: u64,
    content: Content<'a>,
    /// The field with its header.
    whole: &'a [u8],
}

enum Content<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Fixed,
}

struct Fields<'a>(&'a [u8]);

impl<'a> Iterator for Fields<'a> {
    type Item = Option<Field<'a>>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() {
            return None;
        }
        let field = field(&mut self.0);
        if field.is_none() {
            self.0 = &[];
        }
        Some(field)
    }
}

fn field<'a>(rest: &mut &'a [u8]) -> Option<Field<'a>> {
    let start = *rest;
    let header = number(rest)?;
    let content = match header & 7 {
        0 => Content::Number(number(rest)?),
        1 => {
            rest.split_off(..8)?;
            Content::Fixed
        }
        2 => {
            let size = usize::try_from(number(rest)?).ok()?;
            Content::Bytes(rest.split_off(..size)?)
        }
        5 => {
            rest.split_off(..4)?;
            Content::Fixed
        }
        _ => return None,
    };
    Some(Field {
        number: header >> 3,
        content,
        whole: &start[..start.len() - rest.len()],
    })
}

fn number(rest: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let byte = *rest.split_off_first()?;
        value |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return Some(value);
        }
    }
    None
}

fn put(out: &mut Vec<u8>, mut value: u64) {
    while value >= 128 {
        out.push(value.to_le_bytes()[0] | 128);
        value >>= 7;
    }
    out.push(value.to_le_bytes()[0]);
}

fn write(out: &mut Vec<u8>, number: u64, bytes: &[u8]) {
    put(out, number << 3 | 2);
    put(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tensor(name: &str, bytes: &[u8]) -> Vec<u8> {
        let mut tensor = Vec::new();
        put(&mut tensor, DIMENSIONS << 3);
        put(&mut tensor, bytes.len() as u64);
        put(&mut tensor, TYPE << 3);
        put(&mut tensor, UINT8);
        write(&mut tensor, NAME, name.as_bytes());
        write(&mut tensor, BYTES, bytes);
        tensor
    }

    #[test]
    fn large_weights_leave_the_graph_and_the_rest_stays() {
        let mut graph = Vec::new();
        write(&mut graph, 1, b"a node");
        write(&mut graph, GRAPH_WEIGHTS, &tensor("small", &[1; 10]));
        write(&mut graph, GRAPH_WEIGHTS, &tensor("large", &[7; 5000]));
        write(&mut graph, 2, b"name of the graph");
        let mut file = Vec::new();
        put(&mut file, 1 << 3);
        put(&mut file, 8);
        write(&mut file, MODEL_GRAPH, &graph);

        let weights = split(&file).unwrap();
        assert_eq!(weights.values.len(), 1);
        assert_eq!(weights.values[0].0, "large");
        assert!(weights.graph.len() < 200);
        let has = |text: &[u8]| weights.graph.windows(text.len()).any(|w| w == text);
        assert!(has(b"a node") && has(b"name of the graph") && has(&[1; 10]) && has(b"location"));
        assert!(!has(&[7; 10]));
        assert!(split(&file[..file.len() - 1]).is_none());
    }
}
