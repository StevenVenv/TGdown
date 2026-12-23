pub use super::args::asys_menu::*;
pub use super::entity::sys_menu::{self, ActiveModel, Model as SysMenuModel};
use super::entity::sys_role_menu;
use crate::model::prelude::*;

impl SysMenuModel {
    /// Keep the Telegram settings entry as one page while preserving the
    /// existing feature components behind its tabs. This is idempotent so
    /// older databases are upgraded automatically on application startup.
    pub async fn normalize_tg_download_menu() -> Result<()> {
        let db = DB_WRITE().await;
        let parent = match sys_menu::Entity::find()
            .filter(sys_menu::Column::Name.eq("TgDownload"))
            .one(db)
            .await?
        {
            Some(parent) => parent,
            None => {
                new_tg_menu(
                    GID().await,
                    0,
                    "TgDownload",
                    "TG 下载",
                    "/tg-download",
                    "#",
                    10,
                )
                .insert(db)
                .await?
            }
        };
        let settings = sys_menu::Entity::find()
            .filter(sys_menu::Column::Pid.eq(parent.id))
            .filter(sys_menu::Column::Name.is_in(["TgAppConfig", "TgAccountSettings"]))
            .one(db)
            .await?;
        let settings_id = match settings {
            Some(settings) => settings.id,
            None => {
                new_tg_menu(
                    GID().await,
                    parent.id,
                    "TgAccountSettings",
                    "账号设置",
                    "account-settings",
                    "views/Tg/AccountSettings/AccountSettings",
                    0,
                )
                .insert(db)
                .await?
                .id
            }
        };
        for menu_id in [parent.id, settings_id] {
            if sys_role_menu::Entity::find_by_id((1_i64, menu_id))
                .one(db)
                .await?
                .is_none()
            {
                sys_role_menu::Entity::insert(sys_role_menu::ActiveModel {
                    role_id: Set(1),
                    menu_id: Set(menu_id),
                })
                .exec(db)
                .await?;
            }
        }

        if let Some(app_menu) = sys_menu::Entity::find()
            .filter(sys_menu::Column::Pid.eq(parent.id))
            .filter(sys_menu::Column::Name.eq("TgAppConfig"))
            .one(db)
            .await?
        {
            let mut active: ActiveModel = app_menu.into();
            active.title = Set("账号设置".to_string());
            active.name = Set(Some("TgAccountSettings".to_string()));
            active.path = Set(Some("account-settings".to_string()));
            active.component = Set(Some("views/Tg/AccountSettings/AccountSettings".to_string()));
            active.order = Set(0);
            active.hidden = Set("0".to_string());
            active.updated_at = Set(Some(Local::now().naive_local()));
            active.update(db).await?;
        }

        sys_menu::Entity::update_many()
            .col_expr(sys_menu::Column::Hidden, Expr::value("1"))
            .col_expr(
                sys_menu::Column::UpdatedAt,
                Expr::value(Local::now().naive_local()),
            )
            .filter(sys_menu::Column::Pid.eq(parent.id))
            .filter(sys_menu::Column::Name.is_in(["TgUser", "TgBot", "TgProxy"]))
            .exec(db)
            .await?;

        let media_id = 7600000000000000006_i64;
        if sys_menu::Entity::find_by_id(media_id)
            .one(db)
            .await?
            .is_none()
        {
            let now = Local::now().naive_local();
            sys_menu::Entity::insert(ActiveModel {
                id: Set(media_id),
                name: Set(Some("TgDownloadMedia".to_string())),
                title: Set("媒体下载".to_string()),
                pid: Set(parent.id),
                order: Set(1),
                path: Set(Some("download".to_string())),
                component: Set(Some("views/Tg/Download/Download".to_string())),
                menu_type: Set("C".to_string()),
                hidden: Set("0".to_string()),
                status: Set("0".to_string()),
                no_cache: Set("0".to_string()),
                active_menu: Set("0".to_string()),
                always_show: Set("0".to_string()),
                breadcrumb: Set("1".to_string()),
                affix: Set("0".to_string()),
                no_tags_view: Set("0".to_string()),
                can_to: Set("0".to_string()),
                icon: Set(Some("#".to_string())),
                created_at: Set(Some(now)),
                updated_at: Set(Some(now)),
                ..Default::default()
            })
            .exec(db)
            .await?;
        }
        let role_id = 1_i64;
        if sys_role_menu::Entity::find_by_id((role_id, media_id))
            .one(db)
            .await?
            .is_none()
        {
            sys_role_menu::Entity::insert(sys_role_menu::ActiveModel {
                role_id: Set(role_id),
                menu_id: Set(media_id),
            })
            .exec(db)
            .await?;
        }

        let templates_id = 7600000000000000007_i64;
        if sys_menu::Entity::find_by_id(templates_id)
            .one(db)
            .await?
            .is_none()
        {
            let now = Local::now().naive_local();
            sys_menu::Entity::insert(ActiveModel {
                id: Set(templates_id),
                name: Set(Some("TgDownloadTemplates".to_string())),
                title: Set("任务模板".to_string()),
                pid: Set(parent.id),
                order: Set(2),
                path: Set(Some("download-templates".to_string())),
                component: Set(Some(
                    "views/Tg/DownloadTemplates/DownloadTemplates".to_string(),
                )),
                menu_type: Set("C".to_string()),
                hidden: Set("0".to_string()),
                status: Set("0".to_string()),
                no_cache: Set("0".to_string()),
                active_menu: Set("0".to_string()),
                always_show: Set("0".to_string()),
                breadcrumb: Set("1".to_string()),
                affix: Set("0".to_string()),
                no_tags_view: Set("0".to_string()),
                can_to: Set("0".to_string()),
                icon: Set(Some("#".to_string())),
                created_at: Set(Some(now)),
                updated_at: Set(Some(now)),
                ..Default::default()
            })
            .exec(db)
            .await?;
        }
        if sys_role_menu::Entity::find_by_id((role_id, templates_id))
            .one(db)
            .await?
            .is_none()
        {
            sys_role_menu::Entity::insert(sys_role_menu::ActiveModel {
                role_id: Set(role_id),
                menu_id: Set(templates_id),
            })
            .exec(db)
            .await?;
        }

        if let Some(template_menu) = sys_menu::Entity::find_by_id(templates_id).one(db).await? {
            let mut active: ActiveModel = template_menu.into();
            active.title = Set("任务模板".to_string());
            active.name = Set(Some("TgDownloadTemplates".to_string()));
            active.path = Set(Some("download-templates".to_string()));
            active.component = Set(Some(
                "views/Tg/DownloadTemplates/DownloadTemplates".to_string(),
            ));
            active.order = Set(2);
            active.hidden = Set("0".to_string());
            active.status = Set("0".to_string());
            active.updated_at = Set(Some(Local::now().naive_local()));
            active.update(db).await?;
        }

        Ok(())
    }

    pub async fn list(arg: PageParams) -> Result<ListData<MenuResp>> {
        let page_num = arg.page_num.unwrap_or(1);
        let page_per_size = arg.page_size.unwrap_or(10);
        let db = DB().await;
        let mut rmodel = sys_menu::Entity::find();

        rmodel = rmodel.filter(sys_menu::Column::DeletedAt.is_null());

        let total = rmodel.clone().count(db).await.unwrap();
        let paginator = rmodel
            .order_by_asc(sys_menu::Column::Order)
            .into_model::<MenuResp>()
            .paginate(db, page_per_size);
        let total_pages = paginator.num_pages().await?;
        let list = paginator.fetch_page(page_num - 1).await?;

        let res = ListData {
            list,
            total,
            total_pages,
            page_num,
        };
        Ok(res)
    }

    pub async fn add(arg: MenuAdd) -> Result<String> {
        let db = DB().await;
        let rmodel = sys_menu::Entity::find()
            .filter(
                Condition::all()
                    .add(sys_menu::Column::Pid.eq(arg.pid))
                    .add(sys_menu::Column::Path.eq(arg.path.clone())),
            )
            .one(db)
            .await?;
        if rmodel.is_some() {
            return Err("Add Failed".into());
        }

        let id = GID().await;
        let now = Local::now().naive_local();
        let amodel: ActiveModel = sys_menu::ActiveModel {
            id: Set(id),
            name: Set(arg.name),
            title: Set(arg.meta.title),
            i18nkey: Set(arg.meta.i18nkey),
            pid: Set(arg.pid),
            order: Set(arg.order),
            path: Set(arg.path),
            component: Set(arg.component),
            redirect: Set(arg.redirect),
            no_cache: Set(arg.meta.no_cache),
            menu_type: Set(arg.menu_type),
            hidden: Set(arg.meta.hidden),
            status: Set(arg.status),
            perms: Set(None),
            icon: Set(arg.meta.icon),
            breadcrumb: Set(arg.meta.breadcrumb),
            active_menu: Set(arg.meta.active_menu),
            no_tags_view: Set(arg.meta.no_tags_view),
            can_to: Set(arg.meta.can_to),
            affix: Set(arg.meta.affix),
            always_show: Set(arg.meta.always_show),
            remark: Set(arg.remark),
            created_at: Set(Some(now)),
            updated_at: Set(Some(now)),
            ..Default::default()
        };
        amodel.insert(db).await?;
        Ok("Success".to_string())
    }

    pub async fn edit(arg: MenuEdit) -> Result<String> {
        info!("Edit Menu:{:?}", arg.clone());
        let db = DB().await;

        let rmodel = sys_menu::Entity::find_by_id(arg.id).one(db).await?;
        let model = if let Some(model) = rmodel {
            model
        } else {
            return Err("Model Failed".into());
        };
        let now = Local::now().naive_local();
        let mut amodel: sys_menu::ActiveModel = model.into();
        amodel.pid = Set(arg.pid);
        amodel.name = Set(arg.name);
        amodel.title = Set(arg.meta.title);
        amodel.menu_type = Set(arg.menu_type);
        amodel.path = Set(arg.path);
        amodel.component = Set(arg.component);
        amodel.status = Set(arg.status);
        amodel.order = Set(arg.order);
        amodel.icon = Set(arg.meta.icon);
        amodel.hidden = Set(arg.meta.hidden);
        amodel.no_cache = Set(arg.meta.no_cache);
        amodel.redirect = Set(arg.redirect);
        amodel.i18nkey = Set(arg.meta.i18nkey);
        amodel.breadcrumb = Set(arg.meta.breadcrumb);
        amodel.active_menu = Set(arg.meta.active_menu);
        amodel.no_tags_view = Set(arg.meta.no_tags_view);
        amodel.can_to = Set(arg.meta.can_to);
        amodel.remark = Set(arg.remark);
        amodel.updated_at = Set(Some(now));
        amodel.update(db).await?;
        Ok("Success".to_string())
    }

    pub async fn del(arg: MenuDel) -> Result<String> {
        let db = DB().await;
        let rmodel = sys_menu::Entity::find()
            .filter(sys_menu::Column::Pid.eq(arg.id))
            .count(db)
            .await?;
        if rmodel > 0 {
            return Err("Failed,There are sub-menu".into());
        }

        sys_menu::Entity::delete_by_id(arg.id).exec(db).await?;
        Ok("Success".to_string())
    }

    pub async fn get_menus(
        is_router: bool,
        is_only_api: bool,
        is_only_enabled: bool,
        role_id: i64,
    ) -> Result<Vec<MenuResp>> {
        let db = DB().await;

        let mut rmodel = sys_menu::Entity::find();
        rmodel = rmodel.filter(sys_menu::Column::DeletedAt.is_null());
        if is_router {
            rmodel = rmodel.filter(sys_menu::Column::MenuType.ne("F"));
        };
        if is_only_api {
            rmodel = rmodel.filter(sys_menu::Column::MenuType.eq("F"));
        };
        if is_only_enabled {
            rmodel = rmodel.filter(sys_menu::Column::Status.eq(0));
        };
        if !APPCOFIG.system.super_role.contains(&role_id) {
            rmodel = rmodel.join_rev(
                JoinType::LeftJoin,
                sys_role_menu::Entity::belongs_to(sys_menu::Entity)
                    .from(sys_role_menu::Column::MenuId)
                    .to(sys_menu::Column::Id)
                    .into(),
            );
            rmodel = rmodel.filter(sys_role_menu::Column::RoleId.eq(role_id));
        }
        let res = rmodel
            .order_by(sys_menu::Column::Order, Order::Asc)
            .into_model::<MenuResp>()
            .all(db)
            .await?;
        Ok(res)
    }
}

fn new_tg_menu(
    id: i64,
    pid: i64,
    name: &str,
    title: &str,
    path: &str,
    component: &str,
    order: i32,
) -> ActiveModel {
    let now = Local::now().naive_local();
    ActiveModel {
        id: Set(id),
        pid: Set(pid),
        name: Set(Some(name.to_owned())),
        title: Set(title.to_owned()),
        path: Set(Some(path.to_owned())),
        component: Set(Some(component.to_owned())),
        menu_type: Set(if pid == 0 { "M" } else { "C" }.to_owned()),
        order: Set(order),
        hidden: Set("0".to_owned()),
        status: Set("0".to_owned()),
        no_cache: Set("0".to_owned()),
        active_menu: Set("0".to_owned()),
        always_show: Set("0".to_owned()),
        breadcrumb: Set("1".to_owned()),
        affix: Set("0".to_owned()),
        no_tags_view: Set("0".to_owned()),
        can_to: Set("0".to_owned()),
        icon: Set(Some("vi-ep:download".to_owned())),
        created_at: Set(Some(now)),
        updated_at: Set(Some(now)),
        ..Default::default()
    }
}
