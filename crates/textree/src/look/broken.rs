//! The links that do not resolve, a part at a time.

use serde::Serialize;

use super::size::Room;
use super::{check_room, folder_path, is_under, too_small, LookError};
use crate::graph::ReadError;
use crate::Snapshot;

/// Which broken links to see.
#[derive(Clone, Debug, Default)]
pub struct BrokenRequest {
    /// Only links in documents of this folder.
    pub path: Option<String>,
    pub skip: usize,
    pub max_tokens: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BrokenAt {
    pub path: String,
    pub line: usize,
    pub link: String,
}

/// Broken links in path and line order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Broken {
    pub broken: Vec<BrokenAt>,
    pub total: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<usize>,
    /// Documents that could not be read, so their links are not known.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<ReadError>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unreadable_left: Option<usize>,
}

pub fn broken(snapshot: &Snapshot, request: &BrokenRequest) -> Result<Broken, LookError> {
    check_room(request.max_tokens)?;
    let folder = folder_path(snapshot, request.path.as_deref())?;
    let links: Vec<BrokenAt> = snapshot
        .graph()
        .broken
        .into_iter()
        .filter(|b| is_under(&b.from, &folder))
        .map(|b| BrokenAt {
            path: b.from,
            line: b.line,
            link: b.link,
        })
        .collect();
    let mut unreadable: Vec<ReadError> = snapshot
        .unreadable
        .iter()
        .filter(|u| is_under(&u.path, &folder))
        .map(|u| ReadError {
            path: u.path.clone(),
            message: u.message.clone(),
        })
        .collect();
    unreadable.sort_by(|a, b| a.path.cmp(&b.path));
    let mut out = Broken {
        broken: Vec::new(),
        total: links.len(),
        next: None,
        unreadable: Vec::new(),
        unreadable_left: None,
    };
    let mut room = Room::new(request.max_tokens);
    room.take(&Broken {
        next: Some(links.len()),
        unreadable_left: Some(unreadable.len()),
        ..out.clone()
    });
    if request.skip == 0 {
        // The key and the brackets around them.
        room.take_units(30);
        let mut part = room.share(4);
        for u in &unreadable {
            if !part.take(u) {
                break;
            }
            room.take(u);
            out.unreadable.push(u.clone());
        }
        let left = unreadable.len() - out.unreadable.len();
        out.unreadable_left = (left > 0).then_some(left);
    }
    for link in links.into_iter().skip(request.skip) {
        if !room.take(&link) {
            if out.broken.is_empty() {
                return Err(too_small());
            }
            out.next = Some(request.skip + out.broken.len());
            break;
        }
        out.broken.push(link);
    }
    Ok(out)
}
