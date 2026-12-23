//! Keep the four routing examples separate from the generated CRUD model.
use super::mtest_api::{test_api, TestApiEdit, TestApiModel};
use crate::model::prelude::*;

impl TestApiModel {
    pub async fn db_index_test(arg: TestApiEdit) -> Result<String> {
        let read = if APPCOFIG.databases.len() > 1 { 1 } else { 0 };
        edit_on(arg, DB_BY_INDEX(read).await, DB_BY_INDEX(0).await).await
    }

    pub async fn db_name_test(arg: TestApiEdit) -> Result<String> {
        let Some(name) = APPCOFIG
            .db_routing
            .as_ref()
            .and_then(|r| r.default.as_deref())
        else {
            return Self::edit(arg).await;
        };
        let db = DB_BY_NAME(name).await;
        edit_on(arg, db, db).await
    }

    pub async fn db_read_write_test(arg: TestApiEdit) -> Result<String> {
        edit_on(arg, DB_READ().await, DB_WRITE().await).await
    }

    pub async fn db_auto_test(arg: TestApiEdit) -> Result<String> {
        edit_on(arg, DB_AUTO(), DB_AUTO()).await
    }
}

async fn edit_on<C: ConnectionTrait>(arg: TestApiEdit, read: &C, write: &C) -> Result<String> {
    let Some(model) = test_api::Entity::find_by_id(arg.id).one(read).await? else {
        return Err("Record not found".into());
    };
    let mut record: test_api::ActiveModel = model.into();
    record.name = Set(arg.name);
    record.age = Set(arg.age);
    record.email = Set(arg.email);
    record.updated_at = Set(Local::now().naive_local());
    record.update(write).await?;
    Ok("Successfully updated record".into())
}
