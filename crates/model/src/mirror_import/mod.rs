//! Keeps copies of another store's documents in this deployment with their
//! ids and creation times (`/api/streaming_import/mirror_documents`): a put
//! inserts the document under its id or replaces the one there, a delete
//! removes it if present. Admin only; no function runs.

use std::{
    collections::BTreeMap,
    str::FromStr,
};

use common::{
    document::CreationTime,
    runtime::Runtime,
};
use database::{
    Transaction,
    UserFacingModel,
};
use errors::ErrorMetadata;
use serde::{
    Deserialize,
    Serialize,
};
use value::{
    ConvexObject,
    DeveloperDocumentId,
    TableName,
    TableNamespace,
};

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum MirrorWrite {
    #[serde(rename_all = "camelCase")]
    Put {
        table: String,
        id: String,
        creation_time: f64,
        /// The document without its system fields.
        #[serde(with = "value::json_object")]
        value: ConvexObject,
    },
    #[serde(rename_all = "camelCase")]
    Delete { table: String, id: String },
}

pub struct MirrorImportModel<'a, RT: Runtime> {
    tx: &'a mut Transaction<RT>,
}

impl<'a, RT: Runtime> MirrorImportModel<'a, RT> {
    pub fn new(tx: &'a mut Transaction<RT>) -> Self {
        Self { tx }
    }

    /// The root component's tables and their numbers.
    pub fn table_numbers(&mut self) -> BTreeMap<String, u32> {
        self.tx
            .table_mapping()
            .namespace(TableNamespace::root_component())
            .iter_active_user_tables()
            .map(|(_, number, name)| (name.to_string(), number.into()))
            .collect()
    }

    pub async fn apply(&mut self, write: MirrorWrite) -> anyhow::Result<()> {
        let namespace = TableNamespace::root_component();
        match write {
            MirrorWrite::Put {
                table,
                id,
                creation_time,
                value,
            } => {
                let table = TableName::from_str(&table)?;
                let id = parse_id(&id)?;
                let existing = UserFacingModel::new(self.tx, namespace)
                    .get_with_ts(id, None)
                    .await?;
                if existing.is_some() {
                    UserFacingModel::new(self.tx, namespace)
                        .replace(id, value)
                        .await?;
                } else {
                    UserFacingModel::new(self.tx, namespace)
                        .insert_with_id(table, id, CreationTime::try_from(creation_time)?, value)
                        .await?;
                }
            },
            MirrorWrite::Delete { table: _, id } => {
                let id = parse_id(&id)?;
                let existing = UserFacingModel::new(self.tx, namespace)
                    .get_with_ts(id, None)
                    .await?;
                if existing.is_some() {
                    UserFacingModel::new(self.tx, namespace).delete(id).await?;
                }
            },
        }
        Ok(())
    }
}

fn parse_id(id: &str) -> anyhow::Result<DeveloperDocumentId> {
    DeveloperDocumentId::decode(id).map_err(|e| {
        anyhow::anyhow!(ErrorMetadata::bad_request(
            "InvalidId",
            format!("{id} is not a document id: {e}"),
        ))
    })
}
