//! Preserve the boundary between an optional owner and a quoted column
//! in Expr::Col, which also serves as a native template key.
use std::borrow::Cow;

pub(crate) fn quote(owner: Option<&str>, name: &str) -> String {
    let prefix = owner.map_or(0, |table| table.len() + 1);
    let mut text = String::with_capacity(prefix + name.len() + 2);
    if let Some(table) = owner {
        text.push_str(table);
        text.push('.');
    }
    text.push('"');
    for part in name.split_inclusive('"') {
        text.push_str(part);
        if part.ends_with('"') {
            text.push('"');
        }
    }
    text.push('"');
    text
}

pub(crate) struct ColumnRef<'a> {
    pub owner: Option<&'a str>,
    pub name: Cow<'a, str>,
    quoted: bool,
}

impl<'a> ColumnRef<'a> {
    pub fn parse(text: &'a str) -> Self {
        if let Some(prefix) = text.strip_suffix('"') {
            let parts = prefix
                .strip_prefix('"')
                .map(|s| (None, s))
                .or_else(|| prefix.split_once(".\"").map(|(owner, s)| (Some(owner), s)));
            if let Some((owner, leaf)) = parts {
                let name = if leaf.contains('"') {
                    Cow::Owned(leaf.replace("\"\"", "\""))
                } else {
                    Cow::Borrowed(leaf)
                };
                return Self {
                    owner,
                    name,
                    quoted: true,
                };
            }
        }
        let (owner, name) = match text.rsplit_once('.') {
            Some((owner, name)) => (Some(owner), name),
            None => (None, text),
        };
        Self {
            owner,
            name: Cow::Borrowed(name),
            quoted: false,
        }
    }

    pub fn matches(&self, column: &str) -> bool {
        if self.quoted {
            self.name == column
        } else {
            self.name.eq_ignore_ascii_case(column)
        }
    }
}

#[test]
fn delimited_column_round_trips_without_folding_or_splitting() {
    for name in ["cost.v", "열\"이름", "X.\"Y", "*", "NULL"] {
        let quoted = quote(None, name);
        let qualified = quote(Some("T"), name);
        for (text, owner) in [(&quoted, None), (&qualified, Some("T"))] {
            let column = ColumnRef::parse(text);
            assert_eq!(column.owner, owner);
            assert!(column.matches(name));
            assert!(!column.matches("v"));
        }
    }
    assert!(!ColumnRef::parse("\"VALUE\"").matches("value"));
    assert!(ColumnRef::parse("T.VALUE").matches("value"));
}

// SELECT expressions are parsed before FROM declares their aliases.
// Resolve the owners once while preparing this query. A nested SELECT
// has its own scope and has already bound its projection.
pub(super) fn bind_projection(expr: &mut super::ast::Expr, aliases: &[(String, String)]) {
    use super::ast::Expr::*;
    let bind = |child: &mut super::ast::Expr| bind_projection(child, aliases);
    match expr {
        Col(text) => {
            if let Some(owner) = ColumnRef::parse(text).owner {
                if let Some((_, table)) = aliases.iter().find(|(alias, _)| alias == owner) {
                    text.replace_range(..owner.len(), table);
                }
            }
        }
        Bin { left, right, .. } | DistinctFrom { left, right, .. } => {
            bind(left);
            bind(right);
        }
        Un { inner, .. }
        | Prior(inner)
        | IsNull { expr: inner, .. }
        | InSubquery { expr: inner, .. }
        | Cast { expr: inner, .. }
        | Quantified { left: inner, .. }
        | QuantifiedValues { left: inner, .. } => bind(inner),
        Call { args, .. } => args.iter_mut().for_each(bind),
        In { expr, list, .. } => {
            bind(expr);
            list.iter_mut().for_each(bind);
        }
        Like {
            expr,
            pattern,
            escape,
            ..
        } => {
            bind(expr);
            bind(pattern);
            if let Some(escape) = escape {
                bind(escape);
            }
        }
        Between { expr, lo, hi, .. } => {
            bind(expr);
            bind(lo);
            bind(hi);
        }
        Case { base, whens, else_ } => {
            if let Some(base) = base {
                bind(base);
            }
            for (test, value) in whens {
                bind(test);
                bind(value);
            }
            if let Some(other) = else_ {
                bind(other);
            }
        }
        Window {
            args,
            partition_by,
            order_by,
            ..
        } => {
            args.iter_mut().chain(partition_by).for_each(bind);
            for (key, _) in order_by {
                bind(key);
            }
        }
        Lit(_) | Bind(_) | Subquery(_) | Exists(_) | Interval { .. } => {}
    }
}
