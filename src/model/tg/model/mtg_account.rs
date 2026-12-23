use crate::common::error::{Error, Result};
use crate::model::prelude::*;
pub use crate::model::tg::args::atg_account::*;
pub use crate::model::tg::entity::tg_account::{self, ActiveModel, Model as TgAccountModel};
use chrono::Local;

/// 对凭据做掩码处理，避免明文回显到前端
fn mask(secret: &str) -> String {
    if secret.is_empty() {
        return String::new();
    }
    let len = secret.chars().count();
    if len <= 8 {
        return "*".repeat(len);
    }
    let head: String = secret.chars().take(4).collect();
    let tail: String = secret.chars().skip(len - 4).collect();
    format!("{head}{}{tail}", "*".repeat(len - 8))
}

impl TgAccountModel {
    fn account_type_label(account_type: &str) -> &'static str {
        match account_type {
            "bot" => "机器人",
            _ => "TG 账号",
        }
    }

    async fn ensure_unique_name(
        db: &DatabaseConnection,
        account_type: &str,
        name: &str,
        exclude_id: Option<i64>,
    ) -> Result<()> {
        if name.is_empty() {
            return Err(Error::bad_request("账号名称不能为空"));
        }
        let mut query = tg_account::Entity::find()
            .filter(tg_account::Column::AccountType.eq(account_type))
            .filter(tg_account::Column::Name.eq(name));
        if let Some(id) = exclude_id {
            query = query.filter(tg_account::Column::Id.ne(id));
        }
        if query.one(db).await?.is_some() {
            return Err(Error::conflict(format!(
                "{}名称“{}”已存在，请换一个名称",
                Self::account_type_label(account_type),
                name
            )));
        }
        Ok(())
    }

    /// 分页查询账号列表
    pub async fn list(arg: PageParams, search: TgAccountSearch) -> Result<ListData<TgAccountResp>> {
        let (page_num, page_per_size) = super::pagination(&arg)?;
        let db = DB_WRITE().await;

        let mut rmodel = tg_account::Entity::find();
        if let Some(t) = search.account_type {
            if !t.trim().is_empty() {
                rmodel = rmodel.filter(tg_account::Column::AccountType.eq(t));
            }
        }
        if let Some(name) = search.name {
            if !name.trim().is_empty() {
                rmodel = rmodel.filter(tg_account::Column::Name.contains(name));
            }
        }
        if let Some(status) = search.status {
            if !status.trim().is_empty() {
                rmodel = rmodel.filter(tg_account::Column::Status.eq(status));
            }
        }

        let total = rmodel.clone().count(db).await?;
        let paginator = rmodel
            .order_by_desc(tg_account::Column::Id)
            .paginate(db, page_per_size);
        let total_pages = total.div_ceil(page_per_size);
        let list: Vec<TgAccountResp> = paginator
            .fetch_page(page_num - 1)
            .await?
            .into_iter()
            .map(|m| TgAccountResp {
                id: m.id,
                account_type: m.account_type,
                name: m.name,
                api_id: m.api_id,
                api_hash: mask(&m.api_hash),
                bot_token: mask(&m.bot_token),
                phone: m.phone,
                session_path: m.session_path,
                status: m.status,
                remark: m.remark,
                last_login_at: m.last_login_at,
                created_at: m.created_at,
                updated_at: m.updated_at,
            })
            .collect();

        Ok(ListData {
            list,
            total,
            total_pages,
            page_num,
        })
    }

    /// 新增账号
    pub async fn add(arg: TgAccountAdd) -> Result<String> {
        let db = DB_WRITE().await;
        let id = GID().await;
        let now = Local::now().naive_local();
        let account_type = arg.account_type.trim().to_string();
        let name = arg.name.trim().to_string();
        Self::ensure_unique_name(db, &account_type, &name, None).await?;
        let model = tg_account::ActiveModel {
            id: Set(id),
            account_type: Set(account_type),
            name: Set(name),
            api_id: Set(arg.api_id),
            api_hash: Set(arg.api_hash),
            bot_token: Set(arg.bot_token),
            phone: Set(arg.phone),
            session_path: Set(String::new()),
            login_type: Set(String::new()),
            app_id: Set(0),
            app_hash: Set(String::new()),
            status: Set("0".to_string()),
            remark: Set(arg.remark),
            last_login_at: Set(None),
            created_at: Set(Some(now)),
            updated_at: Set(Some(now)),
        };
        tg_account::Entity::insert(model).exec(db).await?;
        Ok(format!("Successfully added record with id: {id}"))
    }

    /// 编辑账号
    pub async fn edit(arg: TgAccountEdit) -> Result<String> {
        let db = DB_WRITE().await;
        if let Some(model) = tg_account::Entity::find_by_id(arg.id).one(db).await? {
            let name = arg.name.trim().to_string();
            Self::ensure_unique_name(db, &model.account_type, &name, Some(arg.id)).await?;
            let masked_api_hash = mask(&model.api_hash);
            let masked_bot_token = mask(&model.bot_token);
            let mut active_model: tg_account::ActiveModel = model.into();
            active_model.name = Set(name);
            if let Some(api_id) = arg.api_id {
                active_model.api_id = Set(api_id);
            }
            if let Some(api_hash) = arg
                .api_hash
                .filter(|value| !value.trim().is_empty() && value != &masked_api_hash)
            {
                active_model.api_hash = Set(api_hash);
            }
            if let Some(bot_token) = arg
                .bot_token
                .filter(|value| !value.trim().is_empty() && value != &masked_bot_token)
            {
                active_model.bot_token = Set(bot_token);
            }
            if let Some(phone) = arg.phone {
                active_model.phone = Set(phone);
            }
            if let Some(status) = arg.status {
                active_model.status = Set(status);
            }
            if let Some(remark) = arg.remark {
                active_model.remark = Set(Some(remark));
            }
            active_model.updated_at = Set(Some(Local::now().naive_local()));
            active_model.update(db).await?;
            Ok("Successfully updated record".to_string())
        } else {
            Err("Record not found".into())
        }
    }

    /// 删除账号
    pub async fn del(arg: TgAccountDel) -> Result<String> {
        Self::delete_on(DB_WRITE().await, arg.id).await
    }

    async fn delete_on(db: &DatabaseConnection, id: i64) -> Result<String> {
        use crate::model::tg::entity::tg_bot_chat;
        let tx = db.begin().await?;
        tg_bot_chat::Entity::delete_many()
            .filter(tg_bot_chat::Column::BotId.eq(id))
            .exec(&tx)
            .await?;
        let result = tg_account::Entity::delete_by_id(id).exec(&tx).await?;
        if result.rows_affected == 0 {
            return Err(Error::not_found("账号不存在"));
        }
        tx.commit().await?;
        Ok("Success".into())
    }

    /// 更新最近登录时间与会话路径
    pub async fn mark_login(id: i64, session_path: String) -> Result<String> {
        let db = DB_WRITE().await;
        if let Some(model) = tg_account::Entity::find_by_id(id).one(db).await? {
            let mut active_model: tg_account::ActiveModel = model.into();
            active_model.last_login_at = Set(Some(Local::now().naive_local()));
            if !session_path.is_empty() {
                active_model.session_path = Set(session_path);
            }
            active_model.updated_at = Set(Some(Local::now().naive_local()));
            active_model.update(db).await?;
            Ok("Success".to_string())
        } else {
            Err("Record not found".into())
        }
    }

    /// 登录流程中输入的手机号应保存到刚创建的账号记录，供以后查看或复用。
    pub async fn update_phone(id: i64, phone: &str) -> Result<()> {
        let db = DB_WRITE().await;
        if let Some(model) = tg_account::Entity::find_by_id(id).one(db).await? {
            let mut active_model: tg_account::ActiveModel = model.into();
            active_model.phone = Set(phone.to_string());
            active_model.updated_at = Set(Some(Local::now().naive_local()));
            active_model.update(db).await?;
            Ok(())
        } else {
            Err("Record not found".into())
        }
    }

    /// 按 id 取出机器人的明文 token（仅服务端内部使用，不返回给前端）
    pub async fn get_bot_token(id: i64) -> Result<String> {
        let db = DB_WRITE().await;
        match tg_account::Entity::find_by_id(id).one(db).await? {
            Some(m) => {
                if m.account_type != "bot" {
                    return Err("该账号不是机器人类型".into());
                }
                if m.bot_token.trim().is_empty() {
                    return Err("该机器人未配置 Bot Token".into());
                }
                Ok(m.bot_token)
            }
            None => Err("账号不存在".into()),
        }
    }

    /// 更新账号状态（由系统检测自动写入，非用户手动设置）
    pub async fn update_status(id: i64, status: &str) -> Result<()> {
        Self::update_status_on(DB_WRITE().await, id, status).await
    }

    async fn update_status_on(db: &DatabaseConnection, id: i64, status: &str) -> Result<()> {
        let model = tg_account::Entity::find_by_id(id)
            .filter(tg_account::Column::AccountType.eq("bot"))
            .one(db)
            .await?
            .ok_or_else(|| Error::not_found("机器人账号不存在"))?;
        let mut am: ActiveModel = model.into();
        // A connectivity check is neither a user edit nor a sign-in.
        am.status = Set(status.to_owned());
        am.updated_at = Set(Some(Local::now().naive_local()));
        am.update(db).await?;
        Ok(())
    }

    /// 取出登录所需的配置
    ///
    /// 优先级：账号单独配置 > 全局设置页配置 > 内置默认值
    pub async fn get_login_config(id: i64) -> Result<LoginConfig> {
        let db = DB_WRITE().await;
        let m = tg_account::Entity::find_by_id(id)
            .one(db)
            .await?
            .ok_or_else(|| crate::common::error::Error::Message("账号不存在".into()))?;
        if m.account_type != "tg" {
            return Err(Error::bad_request("该账号不是个人 Telegram 账号"));
        }
        if m.status != "0" {
            return Err(Error::bad_request("该 Telegram 账号已停用，请先启用账号"));
        }

        // 全局配置（设置页）
        let (global_id, global_hash) =
            crate::model::tg::model::mtg_app_config::TgAppConfigModel::effective().await?;

        Ok(LoginConfig {
            api_id: if m.app_id > 0 {
                m.app_id
            } else if m.api_id > 0 {
                m.api_id
            } else {
                global_id
            },
            api_hash: if !m.app_hash.is_empty() {
                m.app_hash.clone()
            } else if !m.api_hash.is_empty() {
                m.api_hash.clone()
            } else {
                global_hash
            },
            session_path: m.session_path.clone(),
        })
    }

    /// Validate that an account can be used for MTProto publishing.
    /// Bot accounts and accounts without a completed session must be rejected
    /// while creating a download task instead of failing later in the worker.
    pub async fn ensure_logged_in_personal(id: i64) -> Result<()> {
        let db = DB_WRITE().await;
        let model = tg_account::Entity::find_by_id(id)
            .one(db)
            .await?
            .ok_or_else(|| crate::common::error::Error::Message("上传账号不存在".into()))?;
        if model.account_type != "tg" {
            return Err(crate::common::error::Error::Message(
                "上传账号必须是个人 TG 账号，不能使用机器人账号".into(),
            ));
        }
        if model.status != "0" {
            return Err(crate::common::error::Error::Message(
                "上传账号已停用，请先启用账号".into(),
            ));
        }
        if model.session_path.trim().is_empty() {
            return Err(crate::common::error::Error::Message(
                "上传账号尚未完成登录，请先登录 TG 账号".into(),
            ));
        }
        Ok(())
    }

    /// 登录成功后记录会话路径与时间
    pub async fn mark_login_success(id: i64, session_path: &str) -> Result<String> {
        Self::mark_login_on(DB_WRITE().await, id, session_path).await
    }

    async fn mark_login_on(db: &DatabaseConnection, id: i64, session_path: &str) -> Result<String> {
        match tg_account::Entity::find_by_id(id)
            .filter(tg_account::Column::AccountType.eq("tg"))
            .filter(tg_account::Column::Status.eq("0"))
            .one(db)
            .await?
        {
            Some(m) => {
                let mut am: tg_account::ActiveModel = m.into();
                am.session_path = Set(session_path.to_string());
                am.last_login_at = Set(Some(Local::now().naive_local()));
                am.updated_at = Set(Some(Local::now().naive_local()));
                am.update(db).await?;
                Ok("Success".to_string())
            }
            None => Err("Record not found".into()),
        }
    }
}

/// 登录配置
pub struct LoginConfig {
    pub api_id: i32,
    pub api_hash: String,
    pub session_path: String,
}

#[cfg(all(test, feature = "sqlite"))]
mod sqlite_tests {
    use super::*;
    use crate::model::tg::entity::tg_bot_chat;

    #[tokio::test]
    async fn account_checks_preserve_notes_and_delete_only_related_chats() {
        let db = sea_orm::Database::connect("sqlite::memory:").await.unwrap();
        crate::model::tg::schema::ensure_schema_on(&db)
            .await
            .unwrap();
        db.execute_unprepared("INSERT INTO tg_account (id,account_type,name,api_id,api_hash,bot_token,phone,session_path,login_type,app_id,app_hash,status,remark) VALUES (1,'bot','bot',0,'','','','','',0,'','0','Bot 备注'), (2,'tg','personal',0,'','','','','',0,'','0','用户备注')").await.unwrap();
        db.execute_unprepared("INSERT INTO tg_bot_chat (id,bot_id,chat_id,chat_type,title,username,is_admin,admin_rights,member_count) VALUES (10,1,-5,'group','a','','0','',0),(20,3,-5,'group','b','','0','',0)").await.unwrap();
        TgAccountModel::update_status_on(&db, 1, "2").await.unwrap();
        assert!(TgAccountModel::update_status_on(&db, 2, "1").await.is_err());
        TgAccountModel::mark_login_on(&db, 2, "fixture")
            .await
            .unwrap();
        let bot = tg_account::Entity::find_by_id(1_i64)
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        let user = tg_account::Entity::find_by_id(2_i64)
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(bot.remark.as_deref(), Some("Bot 备注"));
        assert_eq!(bot.status, "2");
        assert!(bot.last_login_at.is_none());
        assert_eq!(user.remark.as_deref(), Some("用户备注"));
        assert!(user.last_login_at.is_some());
        assert!(TgAccountModel::delete_on(&db, 3).await.is_err());
        assert_eq!(tg_bot_chat::Entity::find().count(&db).await.unwrap(), 2);
        TgAccountModel::delete_on(&db, 1).await.unwrap();
        let chats = tg_bot_chat::Entity::find().all(&db).await.unwrap();
        assert_eq!(chats.len(), 1);
        assert_eq!(chats[0].bot_id, 3);
    }
}
