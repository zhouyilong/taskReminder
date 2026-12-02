// 浏览器中的 Tauri 运行时模拟（端到端测试与界面预览使用）：在页面脚本之前注入，
// 提供 `window.__TAURI_INTERNALS__`（invoke、transformCallback、metadata），
// 命令在内存中的示例数据上执行，并把每次调用记在 `window.__TAURI_MOCK__.calls` 中供断言。
//
// 示例数据的时间相对于“现在”生成；页面加载前可设置 `window.__TAURI_MOCK_SEED__ = { tasks, ... }` 覆盖。
(() => {
  const pad = value => String(value).padStart(2, "0");
  const fmt = date =>
    `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
  const at = (dayOffset, hour, minute = 0) => {
    const date = new Date();
    date.setDate(date.getDate() + dayOffset);
    date.setHours(hour, minute, 0, 0);
    return fmt(date);
  };
  const now = () => fmt(new Date());
  let nextId = 1;
  const newId = prefix => `${prefix}-${Date.now().toString(36)}-${nextId++}`;

  const task = (id, description, extra = {}) => ({
    id,
    description,
    type: "ONE_TIME",
    status: "PENDING",
    createdAt: at(-3, 9),
    completedAt: null,
    reminderTime: null,
    updatedAt: at(-3, 9),
    deletedAt: null,
    stickyContent: "",
    tags: [],
    priority: 0,
    dueAt: null,
    stickyColor: "",
    sortOrder: null,
    project: "",
    ...extra
  });
  const recurring = (id, description, extra = {}) => ({
    id,
    description,
    type: "RECURRING",
    status: "PENDING",
    createdAt: at(-30, 9),
    intervalMinutes: 60,
    lastTriggered: at(-1, 9),
    nextTrigger: at(1, 9),
    isPaused: false,
    repeatMode: "DAILY",
    scheduleTime: "09:00",
    tags: [],
    endsOn: null,
    remainingCount: null,
    ...extra
  });
  const record = (id, reminderId, description, type, triggerTime, action) => ({
    id,
    reminderId,
    description,
    type,
    triggerTime,
    closeTime: triggerTime,
    action,
    updatedAt: triggerTime,
    deletedAt: null
  });

  const defaultSeed = () => {
    const tasks = [
      task("t-report", "写季度报告", {
        tags: ["工作"],
        priority: 3,
        dueAt: at(2, 18),
        reminderTime: at(2, 17),
        stickyContent: "- [x] 收集数据\n- [x] 写初稿\n- [ ] 请组长审阅\n- [ ] 提交",
        stickyColor: "blue",
        project: "季度总结"
      }),
      task("t-groceries", "买菜", {
        tags: ["生活"],
        project: "家务",
        reminderTime: at(0, 19),
        stickyContent: "- [ ] 牛奶\n- [ ] 鸡蛋\n- [ ] 西红柿"
      }),
      task("t-dentist", "预约牙医", { tags: ["健康"], priority: 1, reminderTime: at(-1, 10) }),
      task("t-ideas", "读书笔记", { stickyContent: "《置身事内》第三章：土地财政与地方债。" }),
      task("t-done-1", "交电费", { status: "COMPLETED", completedAt: at(-1, 20), tags: ["生活"], project: "家务" }),
      task("t-done-2", "提交报销单", { status: "COMPLETED", completedAt: at(-9, 11), tags: ["工作"] }),
      task("t-done-3", "修自行车", { status: "COMPLETED", completedAt: at(-20, 16) })
    ];
    const recurringTasks = [
      recurring("r-standup", "站会", { repeatMode: "WORKDAY", scheduleTime: "09:30", tags: ["工作"] }),
      recurring("r-water", "喝水", { repeatMode: "INTERVAL_RANGE", intervalMinutes: 90, startTime: "09:00", endTime: "18:00", tags: ["健康"] }),
      recurring("r-rent", "交房租", { repeatMode: "MONTHLY_LAST_DAY", scheduleTime: "20:00", tags: ["生活"], endsOn: `${at(90, 0).slice(0, 10)}` }),
      // 已到结束条件（共 21 次已用完）：写入暂停，界面显示“已结束”。
      recurring("r-camp", "训练营打卡", { scheduleTime: "21:00", isPaused: true, remainingCount: 0, nextTrigger: at(1, 21) })
    ];
    const reminderRecords = [];
    // 近 12 周的提醒记录：站会每个工作日一次，喝水每天两次，待办偶尔推迟。
    for (let day = -80; day <= 0; day += 1) {
      const date = new Date();
      date.setDate(date.getDate() + day);
      const weekday = date.getDay();
      if (weekday >= 1 && weekday <= 5) {
        const action = day % 7 === 0 ? "SNOOZED" : day % 5 === 0 ? "DISMISSED" : "COMPLETED";
        reminderRecords.push(record(`rec-standup${day}`, "r-standup", "站会", "RECURRING", at(day, 9, 30), action));
      }
      reminderRecords.push(record(`rec-water-a${day}`, "r-water", "喝水", "RECURRING", at(day, 10, 30), day % 3 === 0 ? "SNOOZED" : "DISMISSED"));
      if (day % 2 === 0) {
        reminderRecords.push(record(`rec-water-b${day}`, "r-water", "喝水", "RECURRING", at(day, 15), "COMPLETED"));
      }
    }
    reminderRecords.push(record("rec-dentist", "t-dentist", "预约牙医", "TASK", at(-1, 10), "SNOOZED"));
    reminderRecords.push(record("rec-power", "t-done-1", "交电费", "TASK", at(-1, 19), "COMPLETED"));
    // 半年以前的记录（v2.2.8 一键清理）。
    reminderRecords.push(record("rec-old-1", "t-old", "去年体检", "TASK", at(-200, 9), "COMPLETED"));
    reminderRecords.push(record("rec-old-2", "r-water", "喝水", "RECURRING", at(-300, 10, 30), "DISMISSED"));
    return { tasks, recurringTasks, reminderRecords };
  };

  const seed = window.__TAURI_MOCK_SEED__ ?? defaultSeed();
  const state = {
    updater: {
      revision: 0, phase: "idle", release: null, currentVersion: "3.1.0",
      serverUrl: "https://updates.example.test", secureTransport: true, platformSupported: true,
      lastCheckAt: null, downloadedBytes: 0, error: null, ...(seed.updater ?? {})
    },
    latestRelease: seed.latestRelease ?? null,
    releases: seed.releases ?? [],
    tasks: seed.tasks ?? [],
    recurringTasks: seed.recurringTasks ?? [],
    reminderRecords: seed.reminderRecords ?? [],
    todoSticky: { open: false, x: null, y: null, width: 300, height: 420, pinned: false, color: "", ...(seed.todoSticky ?? {}) },
    settings: {
      autoStartEnabled: false,
      soundEnabled: true,
      snoozeMinutes: 10,
      stickyNoteEnabled: true,
      stickyNoteContent: "",
      stickyNoteWidth: 360,
      stickyNoteHeight: 520,
      stickyNoteX: null,
      stickyNoteY: null,
      stickyNoteOpacity: 0.95,
      windowOpacity: 1,
      deviceId: "mock-device",
      notificationTheme: "app",
      quickAddEnabled: true,
      quickAddShortcut: "CommandOrControl+Alt+N",
      quietHoursEnabled: false,
      quietHoursStart: "22:00",
      quietHoursEnd: "08:00",
      nativeNotificationEnabled: false,
      stickyToggleShortcut: "",
      stickySnapEnabled: true,
      holidayAutoUpdate: true,
      autoUpdateEnabled: true,
      completedRetentionDays: 30,
      autoBackupKeep: 7,
      attentionEffect: "banner",
      attentionUntilHandled: false,
      attentionIntensity: 2,
      attentionColor: "",
      attentionRepeatMinutes: 0,
      notificationScreen: "cursor",
      secretStorage: "db",
      appMode: "local",
      cloudServerUrl: "",
      cloudUserId: "",
      cloudUsername: "",
      cloudNickname: "",
      cloudUserRole: "",
      cloudMustChangePassword: false,
      lastMergedAccountId: "",
      lastMergedUsername: "",
      ...(seed.settings ?? {})
    },
    cloud: {
      mode: "local",
      state: "local",
      loggedIn: false,
      userId: "",
      username: "",
      nickname: "",
      role: "",
      mustChangePassword: false,
      serverUrl: "http://104.168.101.151:8080",
      defaultServerUrl: "http://104.168.101.151:8080",
      pendingCount: 0,
      lastSyncTime: null,
      error: null,
      isOnline: true,
      users: [
        {
          id: "u-admin",
          username: "admin",
          nickname: "管理员",
          role: "admin",
          roleKey: "admin",
          roleName: "超级管理员",
          enabled: true,
          mustChangePassword: false,
          lastLoginAt: now(),
          createdAt: at(-30, 9),
          taskCount: 3,
          recurringCount: 2,
          recordCount: 10
        },
        {
          id: "u-alice",
          username: "alice",
          nickname: "爱丽丝",
          role: "user",
          roleKey: "user",
          roleName: "普通用户",
          enabled: true,
          mustChangePassword: false,
          lastLoginAt: at(-1, 10),
          createdAt: at(-10, 9),
          taskCount: 5,
          recurringCount: 1,
          recordCount: 4
        }
      ],
      ...(seed.cloud ?? {})
    }
  };

  const callbacks = new Map();
  const listeners = new Map();
  let nextCallback = 1;
  const calls = [];

  const renameTagIn = (oldName, replacement) => {
    const from = normalizeTags([oldName])[0]?.toLowerCase();
    if (!from || replacement === undefined) throw new Error("标签名不能为空");
    let changed = 0;
    for (const item of [...state.tasks, ...state.recurringTasks]) {
      const before = item.tags ?? [];
      if (item.deletedAt || !before.some(tag => tag.toLowerCase() === from)) continue;
      const after = normalizeTags(before.flatMap(tag => (tag.toLowerCase() === from ? (replacement ? [replacement] : []) : [tag])));
      if (after.join(",") === before.join(",")) continue;
      item.tags = after;
      touch(item);
      changed += 1;
    }
    return changed;
  };
  const findTask = id => state.tasks.find(item => item.id === id && !item.deletedAt);
  const findRecurring = id => state.recurringTasks.find(item => item.id === id && !item.deletedAt);
  const touch = item => {
    item.updatedAt = now();
  };
  const normalizeProject = value =>
    Array.from(String(value ?? "").trim().replace(/^[@＠]+/, "")).slice(0, 32).join("").trim();
  const hasEnded = item =>
    (typeof item.remainingCount === "number" && item.remainingCount <= 0) ||
    Boolean(item.endsOn && item.nextTrigger && item.nextTrigger.slice(0, 10) > item.endsOn);
  const normalizeTags = tags => {
    const result = [];
    for (const raw of tags ?? []) {
      const tag = String(raw).trim().replace(/^[#＃]+/, "").replace(/[,，]/g, "").trim();
      if (tag && !result.some(existing => existing.toLowerCase() === tag.toLowerCase())) {
        result.push(tag);
      }
    }
    return result.slice(0, 10);
  };
  const stickySummary = item => ({
    taskId: item.id,
    title: item.description,
    noteType: "TASK",
    content: item.stickyContent ?? "",
    posX: 48,
    posY: 76,
    width: 420,
    height: 300,
    isOpen: !!item.stickyIsOpen,
    isPinned: false,
    createdAt: item.createdAt,
    updatedAt: item.updatedAt ?? item.createdAt,
    reminderTime: item.reminderTime ?? null,
    color: item.stickyColor ?? "",
    visible: !!item.stickyIsOpen
  });
  const emit = (event, payload) => {
    for (const handlerId of listeners.get(event) ?? []) {
      callbacks.get(handlerId)?.({ event, id: handlerId, payload });
    }
  };
  const setUpdaterStatus = patch => {
    state.updater = { ...state.updater, ...patch, revision: state.updater.revision + 1 };
    emit("updater-status", state.updater);
    return state.updater;
  };
  const dataChanged = () => setTimeout(() => emit("data-updated", null), 0);

  const commands = {
    list_active_tasks: () => state.tasks.filter(item => item.status === "PENDING" && !item.deletedAt),
    list_completed_tasks: () => state.tasks.filter(item => item.status === "COMPLETED" && !item.deletedAt),
    list_recurring_tasks: () => state.recurringTasks.filter(item => !item.deletedAt),
    list_reminder_records: () => state.reminderRecords.filter(item => !item.deletedAt),
    create_task: ({ payload }) => {
      const item = task(newId("task"), payload.description, {
        createdAt: now(),
        updatedAt: now(),
        stickyContent: payload.stickyContent ?? "",
        tags: normalizeTags(payload.tags),
        priority: payload.priority ?? 0,
        reminderTime: payload.reminderTime ?? null,
        dueAt: payload.dueAt ?? null,
        project: normalizeProject(payload.project)
      });
      state.tasks.push(item);
      return item;
    },
    quick_add_task: ({ payload }) => commands.create_task({ payload }),
    update_task: ({ task: patch }) => {
      const item = findTask(patch.id);
      if (!item) throw "待办不存在";
      item.description = patch.description;
      if (patch.stickyContent !== undefined) item.stickyContent = patch.stickyContent ?? "";
      if (patch.reminderTime !== undefined) item.reminderTime = patch.reminderTime;
      if (patch.tags !== undefined) item.tags = normalizeTags(patch.tags);
      if (patch.priority !== undefined) item.priority = patch.priority;
      if (patch.dueAt !== undefined) item.dueAt = patch.dueAt;
      if (patch.project !== undefined) item.project = normalizeProject(patch.project);
      touch(item);
    },
    complete_task: ({ id }) => {
      const item = findTask(id);
      if (item) {
        item.status = "COMPLETED";
        item.completedAt = now();
        item.stickyIsOpen = false;
        touch(item);
      }
    },
    uncomplete_task: ({ id }) => {
      const item = findTask(id);
      if (item) {
        item.status = "PENDING";
        item.completedAt = null;
        touch(item);
      }
    },
    delete_task: ({ id }) => {
      const item = findTask(id);
      if (item) {
        item.deletedAt = now();
        touch(item);
      }
    },
    batch_update_tasks: ({ ids, payload }) => {
      let changed = 0;
      for (const id of ids) {
        const item = findTask(id);
        if (!item) continue;
        if (payload.action === "complete") commands.complete_task({ id });
        else if (payload.action === "delete") commands.delete_task({ id });
        else if (payload.action === "addTags") item.tags = normalizeTags([...(item.tags ?? []), ...payload.tags]);
        else if (payload.action === "setPriority") item.priority = payload.priority;
        else if (payload.action === "setProject") item.project = normalizeProject(payload.project);
        else if (payload.action === "setReminder") item.reminderTime = payload.reminderTime;
        touch(item);
        changed += 1;
      }
      return changed;
    },
    // 与后端 db/labels.rs 一致：不区分大小写，作用于未删除的待办（含已完成）与循环提醒，只计实际变化的条目。
    rename_tag: ({ oldName, newName }) => renameTagIn(oldName, normalizeTags([newName])[0]),
    remove_tag: ({ name }) => renameTagIn(name, null),
    rename_project: ({ oldName, newName }) => {
      const from = normalizeProject(oldName).toLowerCase();
      const to = normalizeProject(newName);
      let changed = 0;
      for (const item of state.tasks) {
        if (item.deletedAt || !item.project || item.project.toLowerCase() !== from || item.project === to) continue;
        item.project = to;
        touch(item);
        changed += 1;
      }
      return changed;
    },
    set_task_order: ({ orders }) => {
      for (const { id, sortOrder } of orders) {
        const item = findTask(id);
        if (item) item.sortOrder = sortOrder;
      }
      return orders.length;
    },
    set_sticky_note_color: ({ taskId, color }) => {
      const item = findTask(taskId);
      if (item) item.stickyColor = color;
    },
    set_task_urgent: ({ id, urgent }) => {
      const item = findTask(id);
      if (!item || Boolean(item.urgent) === urgent) return false;
      item.urgent = urgent;
      return true;
    },
    create_recurring_task: ({ payload }) => {
      const item = recurring(newId("rec"), payload.description, { ...payload, createdAt: now(), nextTrigger: at(1, 9), tags: normalizeTags(payload.tags) });
      state.recurringTasks.push(item);
      return item;
    },
    update_recurring_task: ({ task: patch }) => {
      const item = findRecurring(patch.id);
      if (!item) return;
      // 与后端一致：编辑前已结束、编辑后不再结束的自动恢复运行。
      const wasEnded = item.isPaused && hasEnded(item);
      Object.assign(item, patch, { tags: normalizeTags(patch.tags) });
      if (wasEnded && !hasEnded(item)) item.isPaused = false;
      if (hasEnded(item)) item.isPaused = true;
    },
    pause_recurring_task: ({ id }) => {
      const item = findRecurring(id);
      if (item) item.isPaused = true;
    },
    resume_recurring_task: ({ id }) => {
      const item = findRecurring(id);
      if (item && hasEnded(item)) throw "已到结束条件，请先编辑结束条件";
      if (item) item.isPaused = false;
    },
    skip_recurring_occurrence: ({ id }) => findRecurring(id),
    // 临时提醒（v2.2.4）：模拟中替代的总是下次触发（后端取离临时提醒最近的一次）。
    set_recurring_temp_reminder: ({ id, at, replaceNext }) => {
      const item = findRecurring(id);
      if (!item) throw "循环提醒不存在";
      item.tempTrigger = at ?? null;
      item.tempReplaces = at && replaceNext ? item.nextTrigger : null;
      return item;
    },
    preview_recurring_temp_target: ({ id }) => {
      const item = findRecurring(id);
      return item && !item.isPaused ? item.nextTrigger : null;
    },
    delete_recurring_task: ({ id }) => {
      const item = findRecurring(id);
      if (item) item.deletedAt = now();
    },
    delete_reminder_record: ({ id }) => {
      const item = state.reminderRecords.find(entry => entry.id === id);
      if (item) item.deletedAt = now();
    },
    delete_reminder_records: ({ ids }) => ids.forEach(id => commands.delete_reminder_record({ id })),
    delete_reminder_records_before: ({ before }) => {
      const old = state.reminderRecords.filter(entry => !entry.deletedAt && entry.triggerTime < before);
      old.forEach(entry => (entry.deletedAt = now()));
      return old.length;
    },
    list_trash: () => ({
      tasks: state.tasks.filter(item => item.deletedAt),
      recurringTasks: state.recurringTasks.filter(item => item.deletedAt),
      retentionDays: 7
    }),
    preview_recurring_triggers: () => [],
    get_settings: () => ({ ...state.settings }),
    save_settings: ({ settings }) => {
      state.settings = { ...state.settings, ...settings };
    },
    list_sticky_note_summaries: () =>
      state.tasks.filter(item => !item.deletedAt && item.status === "PENDING" && (item.stickyContent || item.stickyIsOpen)).map(stickySummary),
    show_sticky_note: ({ taskId }) => {
      const item = findTask(taskId);
      if (item) item.stickyIsOpen = true;
    },
    open_sticky_note: ({ payload }) => {
      const item = findTask(payload.taskId);
      if (item) item.stickyIsOpen = true;
      return item ? stickySummary(item) : null;
    },
    // 单张便签窗口（sticky-note-item.html?noteId=...）读取便签。
    get_sticky_note: ({ noteId }) => {
      const item = findTask(noteId);
      return item ? stickySummary(item) : null;
    },
    save_sticky_note_content: ({ payload }) => {
      const item = findTask(payload.taskId);
      if (item) item.stickyContent = payload.content;
    },
    close_sticky_note_by_window_label: () => null,
    close_sticky_note: ({ taskId }) => {
      const item = findTask(taskId);
      if (item) item.stickyIsOpen = false;
    },
    // 待办清单便签（v2.2.4）的窗口状态。
    get_todo_sticky_state: () => ({ ...state.todoSticky }),
    open_todo_sticky: () => {
      state.todoSticky.open = true;
      return { ...state.todoSticky };
    },
    close_todo_sticky: () => {
      state.todoSticky.open = false;
      return { ...state.todoSticky };
    },
    set_todo_sticky_pinned: ({ pinned }) => {
      state.todoSticky.pinned = pinned;
      emit("todo-sticky-changed", { ...state.todoSticky });
      return { ...state.todoSticky };
    },
    set_todo_sticky_color: ({ color }) => {
      state.todoSticky.color = color;
      emit("todo-sticky-changed", { ...state.todoSticky });
      return { ...state.todoSticky };
    },
    get_cloud_status: () => ({
      mode: state.cloud.mode,
      state: state.cloud.state,
      loggedIn: state.cloud.loggedIn,
      userId: state.cloud.userId,
      username: state.cloud.username,
      nickname: state.cloud.nickname,
      role: state.cloud.role,
      mustChangePassword: state.cloud.mustChangePassword,
      serverUrl: state.cloud.serverUrl,
      defaultServerUrl: state.cloud.defaultServerUrl,
      pendingCount: state.cloud.pendingCount,
      lastSyncTime: state.cloud.lastSyncTime,
      error: state.cloud.error,
      merge: state.cloud.merge ?? null
    }),
    cloud_test_connection: () => ({ status: "ok", version: "3.1.0", schemaVersion: "3.0.0" }),
    cloud_set_server_url: ({ serverUrl }) => {
      state.settings.cloudServerUrl = serverUrl || "";
      state.cloud.serverUrl = (serverUrl || "").trim() || state.cloud.defaultServerUrl;
      return commands.get_cloud_status();
    },
    cloud_login: ({ payload }) => {
      const target =
        state.cloud.users.find(u => u.username === payload.username) || state.cloud.users[0];
      state.cloud.loggedIn = true;
      state.cloud.userId = target.id;
      state.cloud.username = target.username;
      state.cloud.nickname = target.nickname;
      state.cloud.role = target.role;
      state.cloud.mustChangePassword = target.mustChangePassword;
      if (state.cloud.mode === "cloud") state.cloud.state = "connected";
      state.settings.cloudUserId = target.id;
      state.settings.cloudUsername = target.username;
      state.settings.cloudNickname = target.nickname;
      state.settings.cloudUserRole = target.role;
      emit("cloud-status", commands.get_cloud_status());
      return commands.get_cloud_status();
    },
    cloud_logout: () => {
      state.cloud.loggedIn = false;
      state.cloud.mode = "local";
      state.cloud.state = "local";
      state.cloud.userId = "";
      state.cloud.username = "";
      state.cloud.nickname = "";
      state.cloud.role = "";
      state.settings.appMode = "local";
      emit("cloud-status", commands.get_cloud_status());
      return commands.get_cloud_status();
    },
    cloud_sync_now: () => {
      state.cloud.lastSyncTime = now();
      state.cloud.state = "connected";
      state.cloud.pendingCount = 0;
      emit("cloud-status", commands.get_cloud_status());
      return commands.get_cloud_status();
    },
    cloud_update_profile: ({ nickname }) => {
      state.cloud.nickname = nickname;
      emit("cloud-status", commands.get_cloud_status());
      return {
        id: state.cloud.userId,
        username: state.cloud.username,
        nickname,
        role: state.cloud.role || "user",
        enabled: true,
        mustChangePassword: false,
        createdAt: now()
      };
    },
    cloud_change_password: () => {
      state.cloud.mustChangePassword = false;
      emit("cloud-status", commands.get_cloud_status());
      return {
        id: state.cloud.userId,
        username: state.cloud.username,
        nickname: state.cloud.nickname,
        role: state.cloud.role || "user",
        enabled: true,
        mustChangePassword: false,
        createdAt: now()
      };
    },
    preview_switch_to_cloud: () => {
      const localCounts = {
        activeTasks: state.tasks.filter(t => !t.deletedAt && t.status === "PENDING").length,
        completedTasks: state.tasks.filter(t => !t.deletedAt && t.status === "COMPLETED").length,
        recurringTasks: state.recurringTasks.filter(t => !t.deletedAt).length,
        reminderRecords: state.reminderRecords.filter(t => !t.deletedAt).length
      };
      const crossAccountWarning =
        Boolean(state.cloud.loggedIn) &&
        Boolean(state.settings.lastMergedAccountId) &&
        state.settings.lastMergedAccountId !== state.cloud.userId;
      return {
        loggedIn: state.cloud.loggedIn,
        userId: state.cloud.userId,
        username: state.cloud.username,
        nickname: state.cloud.nickname,
        localCounts,
        lastMergedAccountId: state.settings.lastMergedAccountId,
        lastMergedUsername: state.settings.lastMergedUsername,
        crossAccountWarning
      };
    },
    switch_to_cloud: () => {
      state.cloud.mode = "cloud";
      state.cloud.state = "connected";
      state.settings.appMode = "cloud";
      const status = commands.get_cloud_status();
      emit("cloud-status", status);
      return { status, mergeSummary: null };
    },
    // 后台合并：立即返回带进度的状态，稍后发出 cloud-merge-finished（延迟可由 state.mergeDelayMs 调整）。
    start_cloud_merge: () => {
      state.cloud.merge = { done: 1, total: 4 };
      emit("cloud-status", commands.get_cloud_status());
      setTimeout(() => {
        state.cloud.merge = null;
        state.cloud.mode = "cloud";
        state.cloud.state = "connected";
        state.settings.appMode = "cloud";
        state.settings.lastMergedAccountId = state.cloud.userId;
        state.settings.lastMergedUsername = state.cloud.username;
        const status = commands.get_cloud_status();
        emit("cloud-status", status);
        emit("cloud-merge-finished", {
          success: true,
          error: null,
          mergeSummary: { uploaded: 2, updatedOnServer: 0, serverWins: 0, serverOnly: 0 },
          status
        });
      }, state.mergeDelayMs ?? 1500);
      return commands.get_cloud_status();
    },
    preview_switch_to_local: () => {
      const counts = {
        activeTasks: state.tasks.filter(t => !t.deletedAt && t.status === "PENDING").length,
        completedTasks: state.tasks.filter(t => !t.deletedAt && t.status === "COMPLETED").length,
        recurringTasks: state.recurringTasks.filter(t => !t.deletedAt).length,
        reminderRecords: state.reminderRecords.filter(t => !t.deletedAt).length
      };
      return {
        isOnline: state.cloud.isOnline,
        pendingCount: state.cloud.pendingCount,
        cloudCounts: counts,
        localCounts: counts
      };
    },
    switch_to_local: ({ mergeCloud }) => {
      state.cloud.mode = "local";
      state.cloud.state = "local";
      state.settings.appMode = "local";
      const status = commands.get_cloud_status();
      emit("cloud-status", status);
      return { status, merged: Boolean(mergeCloud) };
    },
    admin_list_users: () => state.cloud.users,
    admin_create_user: ({ payload }) => {
      const created = {
        id: newId("u"),
        username: payload.username,
        nickname: payload.nickname || "",
        role: payload.role || "user",
        roleKey: payload.role || "user",
        roleName: payload.role === "admin" ? "超级管理员" : "普通用户",
        enabled: true,
        mustChangePassword: Boolean(payload.mustChangePassword),
        lastLoginAt: null,
        createdAt: now(),
        taskCount: 0,
        recurringCount: 0,
        recordCount: 0
      };
      state.cloud.users.push(created);
      return created;
    },
    admin_update_user: ({ payload }) => {
      const u = state.cloud.users.find(item => item.id === payload.userId);
      if (!u) throw "目标账号不存在";
      if (payload.enabled !== undefined) u.enabled = payload.enabled;
      if (payload.nickname !== undefined) u.nickname = payload.nickname;
      if (payload.role !== undefined) u.role = payload.role;
      return u;
    },
    admin_reset_password: ({ payload }) => {
      const u = state.cloud.users.find(item => item.id === payload.userId);
      if (!u) throw "目标账号不存在";
      u.mustChangePassword = true;
      return u;
    },
    admin_delete_user: ({ userId }) => {
      state.cloud.users = state.cloud.users.filter(item => item.id !== userId);
      return null;
    },
    get_holiday_years: () => [2025, 2026],
    check_holiday_updates: () => ({ changed: false, years: [2025, 2026] }),
    get_notification_queue: () => [],
    preview_attention: () => null,
    is_dev_mode: () => false,
    get_ui_state: () => null,
    emit_ui_state_changed: () => null,
    apply_quick_add_shortcut: () => null,
    list_backups: () => ({ backups: [], dir: "" }),
    create_backup_now: () => null,
    open_backup_dir: () => null,
    "plugin:app|version": () => "3.1.0",
    "plugin:app|name": () => "任务提醒",
    "plugin:event|listen": ({ event, handler }) => {
      const list = listeners.get(event) ?? [];
      list.push(handler);
      listeners.set(event, list);
      return handler;
    },
    "plugin:event|unlisten": ({ event, eventId }) => {
      listeners.set(
        event,
        (listeners.get(event) ?? []).filter(id => id !== eventId)
      );
    },
    "plugin:event|emit": ({ event, payload }) => emit(event, payload),
    "plugin:event|emit_to": ({ event, payload }) => emit(event, payload),
    get_updater_status: () => state.updater,
    check_for_updates: () => setUpdaterStatus({
      phase: state.latestRelease ? (state.settings.autoUpdateEnabled ? "downloading" : "available") : "idle",
      release: state.latestRelease, lastCheckAt: now(), downloadedBytes: 0, error: null
    }),
    download_update: () => setUpdaterStatus({ phase: "downloading", downloadedBytes: 0, error: null }),
    cancel_update_download: () => setUpdaterStatus({ phase: "available", downloadedBytes: 0 }),
    install_ready_update: () => setUpdaterStatus({ phase: "installing" }),
    acknowledge_updater_quit: () => null,
    admin_list_releases: () => state.releases,
    admin_pick_release_file: () => ({
      path: "/mock/任务提醒_3.1.0_x64_zh-CN.msi",
      fileName: "任务提醒_3.1.0_x64_zh-CN.msi", fileSize: 2048, guessedVersion: "3.1.0"
    }),
    admin_upload_release: ({ upload }) => {
      const release = {
        id: newId("release"), version: upload.version, platform: upload.platform, notes: upload.notes,
        isPublished: upload.isPublished, isLatestPublished: upload.isPublished, publishedAt: now(),
        downloadCount: 0, fileSize: 2048, sha256: "ab".repeat(32)
      };
      state.releases.unshift(release);
      emit("admin-release-upload-progress", { uploadedBytes: 2048, totalBytes: 2048 });
      return release;
    },
    admin_update_release: ({ id, update }) => {
      const release = state.releases.find(entry => entry.id === id);
      Object.assign(release, update);
      if (update.isPublished !== undefined) release.isLatestPublished = update.isPublished;
      return release;
    },
    admin_delete_release: ({ id }) => {
      state.releases = state.releases.filter(entry => entry.id !== id);
    },
    "plugin:window|get_all_windows": () => ["main"],
    "plugin:webview|get_all_webviews": () => [{ windowLabel: "main", label: "main" }]
  };

  const MUTATIONS = new Set([
    "rename_tag",
    "remove_tag",
    "rename_project",
    "create_task",
    "quick_add_task",
    "update_task",
    "complete_task",
    "uncomplete_task",
    "delete_task",
    "batch_update_tasks",
    "set_task_order",
    "set_task_urgent",
    "set_sticky_note_color",
    "create_recurring_task",
    "update_recurring_task",
    "pause_recurring_task",
    "resume_recurring_task",
    "delete_recurring_task",
    "set_recurring_temp_reminder",
    "save_settings"
  ]);

  window.__TAURI_MOCK__ = { state, calls, emit, setUpdaterStatus };
  window.__TAURI_INTERNALS__ = {
    metadata: {
      currentWindow: { label: "main" },
      currentWebview: { label: "main", windowLabel: "main" }
    },
    plugins: {},
    transformCallback(callback, once = false) {
      const id = nextCallback++;
      callbacks.set(id, payload => {
        if (once) callbacks.delete(id);
        return callback?.(payload);
      });
      return id;
    },
    unregisterCallback(id) {
      callbacks.delete(id);
    },
    convertFileSrc: path => path,
    async invoke(cmd, args = {}) {
      calls.push({ cmd, args: JSON.parse(JSON.stringify(args ?? {})) });
      const handler = commands[cmd];
      if (!handler) {
        // 窗口、托盘等其他插件命令在浏览器中没有意义，返回空值。
        return null;
      }
      const result = await handler(args);
      if (MUTATIONS.has(cmd)) dataChanged();
      return result === undefined ? null : JSON.parse(JSON.stringify(result));
    }
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener(event, eventId) {
      commands["plugin:event|unlisten"]({ event, eventId });
    }
  };
})();
