//! Mac 应用菜单。Windows 不安装这份菜单。

#[cfg(target_os = "macos")]
pub fn install(app: &tauri::AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};

    let settings = MenuItem::with_id(app, "settings", "设置…", true, Some("CmdOrCtrl+,"))?;
    let hide = MenuItem::with_id(app, "hide-window", "关闭窗口", true, Some("CmdOrCtrl+W"))?;
    let app_menu = Submenu::with_items(
        app,
        "任务提醒",
        true,
        &[
            &PredefinedMenuItem::about(app, Some("关于任务提醒"), None)?,
            &PredefinedMenuItem::separator(app)?,
            &settings,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, Some("隐藏任务提醒"))?,
            &PredefinedMenuItem::hide_others(app, Some("隐藏其他"))?,
            &PredefinedMenuItem::show_all(app, Some("全部显示"))?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, Some("退出任务提醒"))?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        "编辑",
        true,
        &[
            &PredefinedMenuItem::undo(app, Some("撤销"))?,
            &PredefinedMenuItem::redo(app, Some("重做"))?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, Some("剪切"))?,
            &PredefinedMenuItem::copy(app, Some("复制"))?,
            &PredefinedMenuItem::paste(app, Some("粘贴"))?,
            &PredefinedMenuItem::select_all(app, Some("全选"))?,
        ],
    )?;
    let show_main = MenuItem::with_id(app, "show-main", "主窗口", true, Some("CmdOrCtrl+0"))?;
    let window = Submenu::with_items(
        app,
        "窗口",
        true,
        &[
            &hide,
            &PredefinedMenuItem::minimize(app, Some("最小化"))?,
            &PredefinedMenuItem::maximize(app, Some("缩放"))?,
            &PredefinedMenuItem::fullscreen(app, Some("进入全屏幕"))?,
            &PredefinedMenuItem::separator(app)?,
            &show_main,
            &PredefinedMenuItem::bring_all_to_front(app, Some("前置全部窗口"))?,
        ],
    )?;
    let menu = Menu::with_items(app, &[&app_menu, &edit, &window])?;
    app.set_menu(menu)?;
    // 系统在这个菜单末尾列出已打开的窗口。
    window.set_as_windows_menu_for_nsapp()?;
    app.on_menu_event(|app, event| match event.id().as_ref() {
        "settings" => {
            crate::windows::main_window::show(app);
            let _ = tauri::Emitter::emit(app, "open-settings", ());
        }
        "show-main" => crate::windows::main_window::show(app),
        "hide-window" => crate::macos_app::close_focused_window(app),
        _ => {}
    });
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn install(_app: &tauri::AppHandle) -> tauri::Result<()> {
    Ok(())
}
