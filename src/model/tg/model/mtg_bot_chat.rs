use crate::model::prelude::*;
pub use crate::model::tg::args::atg_bot_chat::*;
pub use crate::model::tg::entity::tg_bot_chat::{self, ActiveModel, Model as TgBotChatModel};
use chrono::Local;

impl TgBotChatModel {
    pub async fn for_bot(bot_id: i64) -> Result<Vec<Self>> {
        let db = DB().await;
        Ok(tg_bot_chat::Entity::find()
            .filter(tg_bot_chat::Column::BotId.eq(bot_id))
            .all(db)
            .await?)
    }

    pub async fn exists_for_bot(bot_id: i64, chat_id: i64) -> Result<bool> {
        let db = DB().await;
        Ok(tg_bot_chat::Entity::find()
            .filter(tg_bot_chat::Column::BotId.eq(bot_id))
            .filter(tg_bot_chat::Column::ChatId.eq(chat_id))
            .one(db)
            .await?
            .is_some())
    }

    /// 分页查询某个机器人的会话列表
    pub async fn list(
        arg: PageParams,
        search: TgBotChatSearch,
    ) -> Result<ListData<TgBotChatChatRow>> {
        let (page_num, page_per_size) = super::pagination(&arg)?;
        let bot_id = search.bot_id.as_deref().map(parse_bot_id).transpose()?;
        let db = DB().await;
        let mut rmodel = tg_bot_chat::Entity::find();
        if let Some(id) = bot_id {
            rmodel = rmodel.filter(tg_bot_chat::Column::BotId.eq(id));
        }
        if let Some(t) = search.chat_type.as_deref() {
            if !t.is_empty() {
                rmodel = rmodel.filter(tg_bot_chat::Column::ChatType.eq(t));
            }
        }
        if let Some(title) = search.title.as_deref() {
            if !title.is_empty() {
                rmodel = rmodel.filter(tg_bot_chat::Column::Title.contains(title));
            }
        }
        if let Some(a) = search.is_admin.as_deref() {
            if !a.is_empty() {
                rmodel = rmodel.filter(tg_bot_chat::Column::IsAdmin.eq(a));
            }
        }

        let total = rmodel.clone().count(db).await?;
        let paginator = rmodel
            .order_by_desc(tg_bot_chat::Column::IsAdmin)
            .order_by_desc(tg_bot_chat::Column::Id)
            .paginate(db, page_per_size);
        let total_pages = total.div_ceil(page_per_size);
        let list: Vec<TgBotChatChatRow> = paginator
            .fetch_page(page_num - 1)
            .await?
            .into_iter()
            .map(|m| TgBotChatChatRow {
                id: m.id,
                bot_id: m.bot_id,
                chat_id: m.chat_id,
                chat_type: m.chat_type,
                title: m.title,
                username: m.username,
                is_admin: m.is_admin,
                admin_rights: m.admin_rights,
                member_count: m.member_count,
                last_sync_at: m.last_sync_at,
            })
            .collect();

        Ok(ListData {
            list,
            total,
            total_pages,
            page_num,
        })
    }

    /// 保存同步结果：存在则更新，不存在则新增
    pub async fn upsert(
        bot_id: i64,
        chat_id: i64,
        chat_type: String,
        title: String,
        username: String,
        is_admin: bool,
        admin_rights: String,
        member_count: i32,
    ) -> Result<()> {
        let db = DB().await;
        let now = Local::now().naive_local();

        let existing = tg_bot_chat::Entity::find()
            .filter(tg_bot_chat::Column::BotId.eq(bot_id))
            .filter(tg_bot_chat::Column::ChatId.eq(chat_id))
            .one(db)
            .await?;

        if let Some(model) = existing {
            let mut am: ActiveModel = model.into();
            am.chat_type = Set(chat_type);
            am.title = Set(title);
            am.username = Set(username);
            am.is_admin = Set(if is_admin { "1" } else { "0" }.to_string());
            am.admin_rights = Set(admin_rights);
            am.member_count = Set(member_count);
            am.last_sync_at = Set(Some(now));
            am.updated_at = Set(Some(now));
            am.update(db).await?;
        } else {
            let id = GID().await;
            let am = ActiveModel {
                id: Set(id),
                bot_id: Set(bot_id),
                chat_id: Set(chat_id),
                chat_type: Set(chat_type),
                title: Set(title),
                username: Set(username),
                is_admin: Set(if is_admin { "1" } else { "0" }.to_string()),
                admin_rights: Set(admin_rights),
                member_count: Set(member_count),
                last_sync_at: Set(Some(now)),
                created_at: Set(Some(now)),
                updated_at: Set(Some(now)),
            };
            tg_bot_chat::Entity::insert(am).exec(db).await?;
        }

        Ok(())
    }

    /// Update discovered chat metadata without changing permissions when Telegram
    /// temporarily refuses a membership lookup or the API is unreachable.
    pub async fn upsert_metadata(
        bot_id: i64,
        chat_id: i64,
        chat_type: String,
        title: String,
        username: String,
    ) -> Result<()> {
        let db = DB().await;
        let now = Local::now().naive_local();
        if let Some(model) = tg_bot_chat::Entity::find()
            .filter(tg_bot_chat::Column::BotId.eq(bot_id))
            .filter(tg_bot_chat::Column::ChatId.eq(chat_id))
            .one(db)
            .await?
        {
            let mut am: ActiveModel = model.into();
            am.chat_type = Set(chat_type);
            am.title = Set(title);
            am.username = Set(username);
            am.updated_at = Set(Some(now));
            am.update(db).await?;
        } else {
            let id = GID().await;
            tg_bot_chat::Entity::insert(ActiveModel {
                id: Set(id),
                bot_id: Set(bot_id),
                chat_id: Set(chat_id),
                chat_type: Set(chat_type),
                title: Set(title),
                username: Set(username),
                is_admin: Set("0".to_string()),
                admin_rights: Set(String::new()),
                member_count: Set(0),
                last_sync_at: Set(None),
                created_at: Set(Some(now)),
                updated_at: Set(Some(now)),
            })
            .exec(db)
            .await?;
        }
        Ok(())
    }

    /// 删除会话记录
    pub async fn del(arg: TgBotChatDel) -> Result<String> {
        let db = DB().await;
        let r = tg_bot_chat::Entity::delete_by_id(arg.id).exec(db).await?;
        if r.rows_affected > 0 {
            Ok("Success".to_string())
        } else {
            Err("delete failed".into())
        }
    }
}

/// 列表返回行（与 Resp 结构一致，独立命名避免与 args 中的类型冲突）
#[derive(Debug, Clone, sea_orm::FromQueryResult, serde::Serialize)]
pub struct TgBotChatChatRow {
    #[sea_orm(select_as = "i64")]
    #[serde(with = "i64_to_string")]
    pub id: i64,
    #[sea_orm(select_as = "i64")]
    #[serde(with = "i64_to_string")]
    pub bot_id: i64,
    #[sea_orm(select_as = "i64")]
    #[serde(with = "i64_to_string")]
    pub chat_id: i64,
    pub chat_type: String,
    pub title: String,
    pub username: String,
    pub is_admin: String,
    pub admin_rights: String,
    pub member_count: i32,
    pub last_sync_at: Option<DateTime>,
}

fn parse_bot_id(value: &str) -> Result<i64> {
    value
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| Error::bad_request("机器人编号无效"))
}
#[cfg(test)]
mod tests {
    #[test]
    fn invalid_bot_filter_is_not_treated_as_all_bots() {
        assert_eq!(
            super::parse_bot_id("7539461212472251392").unwrap(),
            7539461212472251392
        );
        for id in ["", "0", "-1", "abc", "10000000000000000000"] {
            assert!(super::parse_bot_id(id).is_err());
        }
    }
}
