//! Derived relations live in a private catalog. Table snapshots share row
//! storage with the caller, but a SELECT can never remove a caller's table.
use super::{select_rows, ColTy, Column, JoinSpec, Statement, Store, Table, Value};

pub(super) fn materialize(
    outer: &Store,
    derived: &[(String, Box<Statement>)],
    tables: &[String],
    joins: &[JoinSpec],
) -> Result<Option<Store>, String> {
    let sources = tables
        .iter()
        .chain(joins.iter().map(|join| &join.rhs_table));
    if derived.is_empty()
        && (outer.db.views.is_empty()
            || !sources.clone().any(|name| {
                outer.db.table(name).is_none()
                    && outer
                        .db
                        .views
                        .iter()
                        .any(|(view, _)| view.eq_ignore_ascii_case(name))
            }))
    {
        return Ok(None);
    }

    let mut local = Store::memory();
    local.db = outer.db.clone();
    local.reply_limit = outer.reply_limit;
    for (name, query) in derived {
        bind(&mut local, name, query)?;
    }
    for name in sources {
        if local.db.table(name).is_some() {
            continue;
        }
        if let Some(index) = local
            .db
            .views
            .iter()
            .position(|(view, _)| view.eq_ignore_ascii_case(name))
        {
            // A view under construction must not recursively expand itself.
            let (_, query) = local.db.views.swap_remove(index);
            bind(&mut local, name, &query)?;
        }
    }
    Ok(Some(local))
}

fn bind(local: &mut Store, name: &str, query: &Statement) -> Result<(), String> {
    // Evaluate before shadowing so earlier definitions remain visible.
    let (names, rows) = select_rows(local, query)?;
    let ty = rows
        .iter()
        .find_map(|row| match row.first() {
            Some(Value::Int(_)) => Some(ColTy::Int),
            Some(Value::Float(_)) => Some(ColTy::Float),
            _ => None,
        })
        .unwrap_or(ColTy::Text);
    let cols = names
        .into_iter()
        .map(|name| Column {
            name,
            ty: ty.clone(),
            ..Default::default()
        })
        .collect();
    local
        .db
        .synonyms
        .retain(|(alias, _)| !alias.eq_ignore_ascii_case(name));
    local
        .db
        .tables
        .retain(|table| !table.name.eq_ignore_ascii_case(name));
    local.db.add_table(Table {
        name: name.to_owned(),
        cols,
        rows,
        ..Default::default()
    });
    Ok(())
}
