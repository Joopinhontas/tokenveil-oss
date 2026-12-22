//! Parts of the organisation, each one known by a directory group.

use serde::Serialize;

use super::{Result, Store};

#[derive(Debug, Clone, Serialize)]
pub struct Tenant {
    pub id: i64,
    pub name: String,
    pub group_dn: String,
}

impl Store {
    /// In alphabetical order: a user of several tenants belongs to the first.
    pub fn tenants(&self) -> Result<Vec<Tenant>> {
        self.read(|db| {
            let mut query =
                db.prepare("SELECT id, name, group_dn FROM ldap_tenants ORDER BY name, id")?;
            let rows = query.query_map([], |r| {
                Ok(Tenant {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    group_dn: r.get(2)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    pub fn add_tenant(&self, name: &str, group_dn: &str) -> Result<i64> {
        self.write(|db| {
            db.execute(
                "INSERT INTO ldap_tenants (name, group_dn) VALUES (?1, ?2)",
                (name, group_dn),
            )?;
            Ok(db.last_insert_rowid())
        })
    }

    /// Returns false when there is no such tenant.
    pub fn change_tenant(&self, id: i64, name: &str, group_dn: &str) -> Result<bool> {
        self.write(|db| {
            let changed = db.execute(
                "UPDATE ldap_tenants SET name = ?2, group_dn = ?3 WHERE id = ?1",
                (id, name, group_dn),
            )?;
            Ok(changed == 1)
        })
    }

    /// Returns false when there is no such tenant.
    pub fn delete_tenant(&self, id: i64) -> Result<bool> {
        self.write(|db| {
            let deleted = db.execute("DELETE FROM ldap_tenants WHERE id = ?1", [id])?;
            Ok(deleted == 1)
        })
    }
}
