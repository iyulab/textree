//! Looking things up with requests and answers as JSON. Every
//! front end goes through [`answer`], so they give the same answer for the same question.

use super::{
    self as look, BrokenRequest, LookError, PageRequest, Query, RelatedRequest, ReviewRequest,
    TreeRequest,
};
use crate::request::{Failure, FailureKind};
use crate::{ReadPort, Snapshot};
use serde_json::Value;

impl From<LookError> for Failure {
    fn from(e: LookError) -> Self {
        match e {
            LookError::Usage(message) => Failure::usage(message),
            LookError::Stale(path) => Failure {
                kind: FailureKind::Stale,
                lines: vec![
                    format!("stale: {path}"),
                    "the document changed since that page; read it again from the start".into(),
                ],
            },
        }
    }
}

type LookUp = Box<dyn Fn(&Snapshot) -> Result<Value, Failure>>;

/// The look-ups [`answer`] knows.
pub const OPS: [&str; 8] = [
    "find", "read", "related", "tree", "broken", "prepare", "compare", "review",
];

/// Answers one look-up on the hierarchy as it is now.
pub fn answer(store: &dyn ReadPort, op: &str, args: &Value) -> Result<Value, Failure> {
    let args = Args(args);
    // Requests are read before the hierarchy is: a wrong one costs nothing.
    let look: LookUp = match op {
        "find" => {
            let query = Query {
                text: args.required("query")?,
                path: args.text("path")?,
                tag: args.text("tag")?,
                skip: args.number("skip")?.unwrap_or(0),
                max_tokens: args.room()?,
            };
            Box::new(move |s| json(look::find(s, &query)?))
        }
        "read" => {
            let request = PageRequest {
                path: args.required("path")?,
                section: args.text("section")?,
                line: args.number("line")?,
                next: args.text("next")?,
                max_tokens: args.room()?,
            };
            Box::new(move |s| json(look::read(s, &request)?))
        }
        "related" => {
            let request = RelatedRequest {
                path: args.required("path")?,
                section: args.text("section")?,
                skip: args.number("skip")?.unwrap_or(0),
                max_tokens: args.room()?,
            };
            Box::new(move |s| json(look::related(s, &request)?))
        }
        "tree" => {
            let request = TreeRequest {
                path: args.text("path")?,
                depth: args.number("depth")?,
                skip: args.number("skip")?.unwrap_or(0),
                max_tokens: args.number("max_tokens")?,
            };
            Box::new(move |s| json(look::tree(s, &request)?))
        }
        "broken" => {
            let request = BrokenRequest {
                path: args.text("path")?,
                skip: args.number("skip")?.unwrap_or(0),
                max_tokens: args.room()?,
            };
            Box::new(move |s| json(look::broken(s, &request)?))
        }
        "prepare" => {
            let text = args.required("text")?;
            let max_tokens = args.room()?;
            Box::new(move |s| json(look::prepare(s, &text, max_tokens)?))
        }
        "compare" => {
            let plan = args.0.get("plan").cloned().unwrap_or(Value::Null);
            let plan = crate::request::received_plan(&plan, "plan")?;
            let source = args.required("source")?;
            let max_tokens = args.room()?;
            Box::new(move |s| json(look::compare(s, &plan, &source, max_tokens)?))
        }
        "review" => {
            let request = ReviewRequest {
                path: args.text("path")?,
                measure: args.text("measure")?,
                over_children: args.number("over_children")?,
                over_depth: args.number("over_depth")?,
                over_chars: args.number("over_chars")?,
                over_repeated: args.number("over_repeated")?,
                skip: args.number("skip")?.unwrap_or(0),
                max_tokens: args.room()?,
            };
            Box::new(move |s| json(look::review(s, &request)?))
        }
        other => return Err(Failure::usage(format!("unknown look-up: {other}"))),
    };
    look(&Snapshot::read(store))
}

fn json<T: serde::Serialize>(value: T) -> Result<Value, Failure> {
    serde_json::to_value(value).map_err(Failure::usage)
}

struct Args<'a>(&'a Value);

impl Args<'_> {
    fn text(&self, name: &str) -> Result<Option<String>, Failure> {
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(Failure::usage(format!("{name}: expected a string"))),
        }
    }

    fn required(&self, name: &str) -> Result<String, Failure> {
        self.text(name)?
            .ok_or_else(|| Failure::usage(format!("missing argument: {name}")))
    }

    fn number(&self, name: &str) -> Result<Option<usize>, Failure> {
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .map(Some)
                .ok_or_else(|| {
                    Failure::usage(format!("{name}: expected a whole number, 0 or more"))
                }),
        }
    }

    fn room(&self) -> Result<usize, Failure> {
        self.number("max_tokens")?
            .ok_or_else(|| Failure::usage("missing argument: max_tokens"))
    }
}
