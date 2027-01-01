// 浏览器中的 Tauri 运行时模拟（端到端测试与界面预览使用）：在页面脚本之前注入，
// 提供 `window.__TAURI_INTERNALS__`（invoke、transformCallback、metadata），
// 命令在内存中的示例数据上执行，并把每次调用记在 `window.__TAURI_MOCK__.calls` 中供断言。
//
// 示例数据的时间相对于“现在”生成；页面加载前可设置 `window.__TAURI_MOCK_SEED__ = { tasks, ... }` 覆盖。
(() => {
  // 界面文案随平台变化。页面加载前设 `__TAURI_MOCK_PLATFORM__`（MacIntel / Win32 / Linux x86_64）可固定平台，
  // 不受运行用例的机器影响；编辑器的按键也按它判断，要在编辑器里按快捷键的用例不要设。
  const platform = window.__TAURI_MOCK_PLATFORM__;
  if (platform) {
    const agent = { MacIntel: "Macintosh", Win32: "Windows NT 10.0; Win64; x64" }[platform] ?? "X11; Linux x86_64";
    const userAgent = navigator.userAgent.replace(/\([^)]*\)/, `(${agent})`);
    Object.defineProperty(navigator, "platform", { configurable: true, get: () => platform });
    Object.defineProperty(navigator, "userAgent", { configurable: true, get: () => userAgent });
  }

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

  // `withDefaults: true` 时在示例数据上叠加覆盖项（只改回顾状态等少数字段时用）。
  const rawSeed = window.__TAURI_MOCK_SEED__;
  const seed = rawSeed ? (rawSeed.withDefaults ? { ...defaultSeed(), ...rawSeed } : rawSeed) : defaultSeed();
  const state = {
    // 网络代理（v3.2.5）。
    network: { proxyMode: "none", effectiveProxy: null, serverUrl: "https://cloud.example.test", ...(seed.network ?? {}) },
    updater: {
      revision: 0, phase: "idle", release: null, currentVersion: "3.2.31",
      serverUrl: "https://updates.example.test", secureTransport: true, platformSupported: true,
      lastCheckAt: null, downloadedBytes: 0, error: null, ...(seed.updater ?? {})
    },
    latestRelease: seed.latestRelease ?? null,
    releases: seed.releases ?? [],
    notificationQueue: seed.notificationQueue ?? [],
    tasks: seed.tasks ?? [],
    recurringTasks: seed.recurringTasks ?? [],
    reminderRecords: seed.reminderRecords ?? [],
    // v3.2.2：计时记录、计时状态与回顾。默认已看过所有回顾，避免启动时弹出卡片影响其他用例。
    timeSessions: seed.timeSessions ?? [],
    focus: null,
    focusPrefs: {
      focusMinutes: 25, shortBreakMinutes: 5, longBreakMinutes: 15, longBreakEvery: 4,
      autoStartBreak: true, autoStartFocus: false, restReminderMinutes: 60, breakEffect: true, notify: true,
      ...(seed.focusPrefs ?? {})
    },
    // 本地接口（v3.2.3）。
    localApi: {
      config: { enabled: false, port: 18630, allowWrite: true, allowDelete: true, inventoryScope: "none", readingScope: "none", familyScope: "none" },
      token: "trk_mocktoken0123456789abcdef",
      calls: []
    },
    review: {
      prefs: { onFirstOpen: true, weekly: true, offworkTime: "", workdaysOnly: true, ...(seed.reviewPrefs ?? {}) },
      state: { daily: "9999-12-31", weekly: "9999-12-31", ...(seed.reviewState ?? {}) },
      todayIsWorkday: true
    },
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
      stickyNoteOpacity: 1,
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
      mainWindowShortcut: "CommandOrControl+Alt+T",
      chatShortcut: "CommandOrControl+Alt+C",
      screenshotShortcut: "CommandOrControl+Alt+X",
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
      attentionRepeatLimit: 0,
      notificationScreen: "cursor",
      notificationScale: 100,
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

  // 在线聊天（v3.1.1）：会话与消息保存在内存里，时间为服务端的 UTC 格式。
  const minutesAgo = minutes => new Date(Date.now() - minutes * 60_000).toISOString();
  const contact = (id, username, nickname, online) => ({ id, username, nickname, online, lastActiveAt: null });
  const chatMessage = (id, conversationId, senderId, senderName, content, extra = {}) => ({
    id, conversationId, senderId, senderName, content, msgType: "text", replyToId: null, replyTo: null,
    clientMsgId: null, createdAt: minutesAgo(30 - Math.min(id, 29)), recalledAt: null, recalledBy: null, ...extra
  });
  const defaultChat = () => {
    const contacts = [contact("u-alice", "alice", "爱丽丝", true), contact("u-bob", "bob", "小波", false)];
    const conversation = (id, kind, name, extra = {}) => ({
      id, kind, name, ownerId: null, peer: null, memberCount: 3, lastMessage: null, lastMessageAt: null,
      unreadCount: 0, lastReadMsgId: 0, muted: false, myRole: "member", createdAt: minutesAgo(600), ...extra
    });
    return {
      enabled: true,
      features: ["chat.hide", "chat.delete_for_everyone", "chat.search", "chat.files", "chat.typing", "chat.avatars", "chat.pins", "chat.conversation_pin", "chat.favorites", "chat.calls", "chat.drive", "drive.share"],
      fileLimits: { imageMaxBytes: 10 * 1024 * 1024, fileMaxBytes: 50 * 1024 * 1024 },
      // v3.2.6：选择文件对话框返回的文件与已上传的文件。
      pickFiles: [],
      files: {},
      hidden: [],
      // v3.2.17：置顶（最近置顶的在前）与收藏（新收藏的在前）。
      pins: [],
      favorites: [],
      digest: { items: [], totalMessages: 0, totalConversations: 0, popup: false },
      preferences: { notificationEnabled: true, soundEnabled: true, showContent: false, openInMain: false },
      contacts,
      conversations: [
        conversation("public-lobby", "channel", "公共大厅"),
        conversation("c-transfer", "transfer", "文件传输助手", { memberCount: 1 }),
        conversation("c-alice", "direct", "爱丽丝", { peer: contacts[0], memberCount: 2, unreadCount: 2, lastReadMsgId: 1 })
      ],
      members: {},
      messages: [
        chatMessage(1, "c-alice", "u-admin", "管理员", "早上好"),
        chatMessage(2, "c-alice", "u-alice", "爱丽丝", "周五前把发布清单发我"),
        chatMessage(3, "c-alice", "u-alice", "爱丽丝", "参考 https://example.com/guide 和 `pnpm build`\n<img src=x onerror=alert(1)>")
      ]
    };
  };
  const chat = { holdDownloads: false, downloads: [], ...defaultChat(), ...(seed.chat ?? {}) };
  /** 保存文件（v3.2.26）：默认立即完成；`holdDownloads` 时先报告开始，等测试推进。 */
  const heldDownload = (id, path) => {
    if (!chat.holdDownloads) return path;
    emit("chat-download-progress", [id, 0]);
    return new Promise((resolve, reject) => {
      const remove = () => chat.downloads.splice(chat.downloads.findIndex(item => item.id === id), 1);
      chat.downloads.push({
        id,
        progress: received => emit("chat-download-progress", [id, received]),
        finish: (result = path) => {
          remove();
          resolve(result);
        },
        fail: reason => {
          remove();
          reject(reason);
        }
      });
    });
  };
  let nextMessageId = 100;
  let nextFileId = 1;
  // 1×1 的 PNG，供图片消息显示。
  const PNG_BASE64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
  const uploadChatFile = (name, size) => {
    const image = /\.(png|jpe?g|gif|webp|bmp)$/i.test(name);
    const id = `f-${nextFileId++}`;
    const file = {
      id,
      name,
      size,
      mime: image ? "image/png" : "application/octet-stream",
      kind: image ? "image" : "file",
      sha256: id.padEnd(64, "0").replace(/[^0-9a-f]/g, "a"),
      thumbnailSha256: image && chat.thumbnail ? id.padEnd(64, "1").replace(/[^0-9a-f]/g, "a") : undefined,
      deduplicated: false
    };
    chat.files[id] = file;
    return file;
  };
  const saveMockAvatar = (conversationId, avatar) => {
    if (conversationId) findChat(conversationId).avatar = avatar;
    else chat.myAvatar = avatar;
    return { avatar };
  };
  const mockCallSession = () => ({
    call: {
      id: "call-1", conversationId: "c-alice", callerId: "u-admin", callerName: "管理员", calleeId: "u-alice", calleeName: "爱丽丝",
      state: "ringing", ringSeconds: 45
    },
    iceServers: []
  });
  const mockShotFrame = () => {
    if (window.__TAURI_MOCK__.shot) return window.__TAURI_MOCK__.shot.buffer;
    const { width, height } = window.__SCREENSHOT__;
    const pixels = new Uint8ClampedArray(width * height * 4);
    for (let y = 0; y < height; y += 1) {
      for (let x = 0; x < width; x += 1) {
        const i = (y * width + x) * 4;
        pixels[i] = (x * 255) / width;
        pixels[i + 1] = (y * 255) / height;
        pixels[i + 2] = (x ^ y) & 64 ? 200 : 60;
        pixels[i + 3] = 255;
      }
    }
    return pixels.buffer;
  };
  const myChatName = () => state.cloud.nickname || state.cloud.username;
  const findChat = id => {
    const found = chat.conversations.find(item => item.id === id);
    if (!found) throw "会话不存在";
    return found;
  };
  const chatMessagesOf = id =>
    chat.messages
      .filter(item => item.conversationId === id && !chat.hidden.includes(item.id))
      .sort((a, b) => a.id - b.id);
  const chatSummary = item => {
    const messages = chatMessagesOf(item.id);
    const last = messages[messages.length - 1] ?? null;
    return { ...item, lastMessage: last, lastMessageAt: last?.createdAt ?? null };
  };
  const chatDetail = id => ({ conversation: chatSummary(findChat(id)), members: chat.members[id] ?? [] });
  const chatMember = (userId, role) => {
    const known = chat.contacts.find(item => item.id === userId);
    return {
      userId, role, enabled: true,
      username: known?.username ?? state.cloud.username,
      nickname: known?.nickname ?? myChatName(),
      online: known?.online ?? true
    };
  };
  const addConversation = (kind, name, extra) => {
    const created = {
      id: newId("chat"), kind, name, ownerId: null, peer: null, memberCount: 2, lastMessage: null,
      lastMessageAt: null, unreadCount: 0, lastReadMsgId: 0, muted: false, myRole: "member",
      createdAt: minutesAgo(0), ...extra
    };
    chat.conversations.push(created);
    return created;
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
    dueAt: item.dueAt ?? null,
    isNote: !!item.isNote,
    priority: item.priority ?? 0,
    urgent: !!item.urgent,
    visible: !!item.stickyIsOpen
  });
  // 工作台（v3.2.8）：内置目录与服务端常用；测试可改 `workbench.catalog` 后 emit("workbench-changed")。
  const builtinApp = (key, name, description, category, icon, color, sortOrder, featured, keywords = []) => ({
    key, kind: "builtin", name, description, keywords, category, icon, color, sortOrder, featured, minClientVersion: "3.2.8"
  });
  const workbench = {
    catalog: {
      catalogVersion: 1,
      categories: [
        { key: "time", name: "时间日期", sortOrder: 10 },
        { key: "dev", name: "开发工具", sortOrder: 20 },
        { key: "efficiency", name: "效率", sortOrder: 30 },
        { key: "life", name: "生活", sortOrder: 40 }
      ],
      apps: [
        { ...builtinApp("inventory", "物品管理", "东西放在哪、采购与库存，家人一起管理", "life", "box", "amber", 5, true, ["物品", "收纳", "采购", "wpgl", "wpsn"]), minClientVersion: "3.2.9" },
        { ...builtinApp("drive", "微盘", "存放文件，与聊天会话共享", "efficiency", "folder", "blue", 4, true, ["wp"]), minClientVersion: "3.2.18" },
        { ...builtinApp("reading", "阅读成长", "读书计划与每日打卡，可为孩子代管", "life", "book", "green", 6, true, ["ydcz"]), minClientVersion: "3.2.14" },
        builtinApp("family", "家庭日历", "全家共用的日程与待办，到点提醒相关的人", "life", "users", "rose", 3, true, ["家庭", "日程", "待办", "jtrl"]),
        builtinApp("workday-calc", "工作日计算", "两个日期间的工作日数，加减 N 个工作日", "time", "calendar-check", "blue", 10, true, ["gzr"]),
        builtinApp("timestamp", "时间戳转换", "秒 / 毫秒时间戳与本地时间互转", "dev", "clock", "cyan", 20, true, ["unix"]),
        builtinApp("json-format", "JSON 格式化", "格式化、压缩、校验并定位错误行列", "dev", "braces", "violet", 30, true, ["gsh"]),
        builtinApp("qr-generate", "二维码生成", "文本或链接生成二维码，一键复制为图片", "efficiency", "qr", "green", 40, true),
        builtinApp("random-pick", "随机抽签", "从名单抽取若干人，或随机分组", "life", "shuffle", "rose", 50, false),
        builtinApp("password-gen", "密码生成", "按长度和字符集生成强密码，不保存", "dev", "key", "orange", 60, false)
      ]
    },
    favorites: null,
    updatedAt: null
  };
  // 微盘（v3.2.18）：内存版微盘服务端，`drive_api` 按方法与路径分发。
  // 种子 `drive: { supported: false }` 模拟旧服务端；`drive.offline = true` 模拟连不上。
  const drive = (() => {
    const at = () => new Date().toISOString();
    const file = (id, name, mime, size) => ({
      id, name, size, mime, kind: mime.startsWith("image/") ? "image" : "file", sha256: id.replace(/[^0-9a-f]/g, "a").padEnd(64, "0"), available: true
    });
    let next = 1;
    const node = (name, parentId, attachment, extra = {}) => ({
      id: `n-${next++}`, parentId: parentId ?? null, kind: attachment ? "file" : "folder", name, size: attachment?.size ?? 0, file: attachment ?? null,
      createdBy: "u-admin", createdByName: "管理员", createdAt: at(), updatedAt: at(), canManage: true, source: null, ...extra
    });
    const design = node("设计稿", null, null);
    const shared = node("会议资料", null, null, { createdByName: "爱丽丝" });
    return {
      supported: true,
      offline: false,
      version: 1,
      quotaBytes: 2 * 1024 * 1024 * 1024,
      file,
      node,
      trash: {},
      nodes: {
        personal: [
          design,
          node("首页.png", design.id, file("fd1", "首页.png", "image/png", 20480)),
          node("报价单.xlsx", null, file("fd2", "报价单.xlsx", "application/octet-stream", 4096)),
          node("合影.png", null, file("fd3", "合影.png", "image/png", 10240))
        ],
        "c-alice": [shared, node("议程.docx", shared.id, file("fd4", "议程.docx", "application/octet-stream", 2048), { createdByName: "爱丽丝" })]
      },
      // 分享（v3.2.23）：我的分享，以及别人分享、可在应用内打开的链接（分享码 → 提取码与内容）。
      shareSupported: true,
      shares: [],
      publicShares: {
        Xy12Ab34Cd: {
          password: "k7m2",
          info: { code: "Xy12Ab34Cd", title: "旅行照片", sharerName: "爱丽丝", createdAt: at(), expiresAt: null, needsPassword: true, status: "active" },
          nodes: [
            { id: "s-1", parentId: null, kind: "folder", name: "旅行照片", size: 0, mime: "", sha256: "", thumbnailSha256: null, updatedAt: at() },
            { id: "s-2", parentId: "s-1", kind: "file", name: "海边.png", size: 30720, mime: "image/png", sha256: "5".padEnd(64, "0"), thumbnailSha256: null, updatedAt: at() },
            { id: "s-3", parentId: "s-1", kind: "file", name: "行程.pdf", size: 4096, mime: "application/pdf", sha256: "6".padEnd(64, "0"), thumbnailSha256: null, updatedAt: at() }
          ]
        }
      },
      ...(seed.drive ?? {})
    };
  })();
  const driveApi = (method, path, body) => {
    if (drive.offline) throw "无法连接服务器";
    const ok = value => ({ ok: true, status: 200, body: value });
    const fail = (status, message) => ({ ok: false, status, body: { code: "error", message } });
    const [pathname, search = ""] = path.split("?");
    const query = new URLSearchParams(search);
    const parts = pathname.split("/").map(decodeURIComponent);
    const nodesOf = key => (drive.nodes[key] ??= []);
    const spaceOf = key => {
      const files = nodesOf(key).filter(item => item.kind === "file");
      const conversation = chat.conversations.find(item => item.id === key);
      return {
        key, name: conversation?.name ?? "我的微盘", conversationKind: conversation?.kind ?? null, avatar: conversation?.avatar ?? null,
        fileCount: files.length, usedBytes: files.reduce((sum, item) => sum + item.size, 0), quotaBytes: drive.quotaBytes, version: drive.version
      };
    };
    // v3.2.23：分享。
    if (parts[1] === "shares") {
      if (method === "GET") return ok(drive.shares);
      if (parts[2] === "cancel") {
        drive.shares = drive.shares.filter(item => !body.ids.includes(item.id));
        return ok({ ids: body.ids });
      }
      const share = drive.shares.find(item => item.id === parts[2]);
      if (!share) return fail(404, "分享不存在或已被取消");
      if ("password" in body) share.password = body.password;
      if ("expiresInDays" in body) share.expiresAt = body.expiresInDays ? new Date(Date.now() + body.expiresInDays * 86400000).toISOString() : null;
      return ok(share);
    }
    if (parts[1] === "shared") {
      const shared = drive.publicShares[parts[2]];
      if (!shared) return fail(404, "分享不存在或已被取消");
      if (shared.password && (body.password ?? "") !== shared.password) return fail(403, body.password ? "提取码错误" : "请输入提取码");
      return ok({ info: shared.info, nodes: shared.nodes, token: "0a1b2c", own: false });
    }
    // v3.2.22：文件传输助手也有微盘，排在会话微盘最前面。
    if (pathname === "drive/spaces")
      return ok(["personal", ...[...chat.conversations].sort((a, b) => Number(b.kind === "transfer") - Number(a.kind === "transfer")).map(item => item.id)].map(spaceOf));
    const key = parts[2];
    const rest = parts.slice(3);
    const route = `${method} ${rest[0]}${rest[1] && rest[0] !== "nodes" ? `/${rest[1]}` : ""}`;
    const mutate = ids => {
      drive.version += 1;
      setTimeout(() => emit("drive-changed", { key, version: drive.version }), 0);
      return ok({ version: drive.version, ids });
    };
    const withChildren = ids => {
      const found = new Set(ids);
      for (let grew = true; grew; ) {
        grew = false;
        for (const item of nodesOf(key)) if (found.has(item.parentId) && !found.has(item.id)) grew = Boolean(found.add(item.id));
      }
      return found;
    };
    const uniqueName = (parentId, name) => {
      const used = new Set(nodesOf(key).filter(item => (item.parentId ?? null) === (parentId ?? null)).map(item => item.name));
      if (!used.has(name)) return name;
      const dot = name.lastIndexOf(".");
      for (let index = 1; ; index += 1) {
        const candidate = dot > 0 ? `${name.slice(0, dot)} (${index})${name.slice(dot)}` : `${name} (${index})`;
        if (!used.has(candidate)) return candidate;
      }
    };
    const add = (name, parentId, attachment, extra) => {
      const created = drive.node(uniqueName(parentId, name), parentId, attachment, extra);
      nodesOf(key).push(created);
      return created.id;
    };
    if (route === "GET snapshot") return ok({ space: spaceOf(key), nodes: nodesOf(key) });
    if (route === "GET trash") return ok(drive.trash[key] ?? []);
    if (route === "GET chat-files") {
      const keyword = query.get("q") ?? "";
      const messages = chat.messages
        .filter(item => item.conversationId === key && item.attachment && !item.recalledAt && item.content.includes(keyword))
        .filter(item => !query.get("kind") || item.msgType === query.get("kind"))
        .reverse();
      return ok({ messages, hasMore: false });
    }
    if (route === "POST shares") {
      const items = nodesOf(key).filter(item => body.ids.includes(item.id));
      const share = {
        id: `sh-${drive.shares.length + 1}`, code: `Ab12Cd34E${drive.shares.length}`, url: null, spaceKey: key, spaceName: spaceOf(key).name,
        title: items.length > 1 ? `${items[0].name} 等 ${items.length} 项` : items[0].name, itemCount: items.length, liveCount: items.length,
        folder: items.length === 1 && items[0].kind === "folder", password: body.password,
        expiresAt: body.expiresInDays ? new Date(Date.now() + body.expiresInDays * 86400000).toISOString() : null,
        createdAt: at8601(), status: "active", viewCount: 3, downloadCount: 1, saveCount: 0
      };
      drive.shares.unshift(share);
      return ok(share);
    }
    if (route === "POST save-share") {
      const shared = drive.publicShares[body.code];
      const roots = body.ids.length ? shared.nodes.filter(item => body.ids.includes(item.id)) : shared.nodes.filter(item => !item.parentId);
      return mutate(roots.map(item => add(item.name, body.parentId, item.kind === "file" ? drive.file(item.id, item.name, item.mime, item.size) : null)));
    }
    if (route === "POST folders") return mutate([add(body.name.trim(), body.parentId, null)]);
    if (route === "POST files") {
      return mutate(body.files.map(item => add(item.name, body.parentId, { ...chat.files[item.fileId], name: item.name, available: true })));
    }
    if (route === "POST import") {
      return mutate(
        body.sources.map(source => {
          if (source.type === "node") {
            const origin = nodesOf(source.spaceKey).find(item => item.id === source.nodeId);
            return add(origin.name, body.parentId, origin.file);
          }
          const origin =
            source.type === "message"
              ? chat.messages.find(item => item.id === source.messageId)
              : chat.favorites.find(item => item.id === source.favoriteId);
          return add(origin.content, body.parentId, origin.attachment, {
            source: source.type === "message" ? { conversationId: source.conversationId, messageId: source.messageId } : null
          });
        })
      );
    }
    if (rest[0] === "nodes" && rest[1] === "move") {
      for (const item of nodesOf(key)) if (body.ids.includes(item.id)) item.parentId = body.parentId ?? null;
      return mutate(body.ids);
    }
    if (rest[0] === "nodes" && rest[1] === "delete") {
      const removed = withChildren(body.ids);
      const rows = nodesOf(key).filter(item => body.ids.includes(item.id));
      (drive.trash[key] ??= []).unshift(...rows.map(item => ({ ...item, deletedAt: at8601(), deletedByName: "管理员" })));
      drive.nodes[key] = nodesOf(key).filter(item => !removed.has(item.id));
      return mutate(body.ids);
    }
    if (method === "PATCH" && rest[0] === "nodes") {
      const item = nodesOf(key).find(entry => entry.id === rest[1]);
      if (!item) return fail(404, "文件不存在");
      if (nodesOf(key).some(entry => entry !== item && (entry.parentId ?? null) === (item.parentId ?? null) && entry.name === body.name)) {
        return fail(409, "同一位置已有同名的文件或文件夹");
      }
      item.name = body.name;
      return mutate([item.id]);
    }
    if (route === "POST trash/restore" || route === "POST trash/purge") {
      const rows = (drive.trash[key] ?? []).filter(item => body.ids.includes(item.id));
      drive.trash[key] = (drive.trash[key] ?? []).filter(item => !body.ids.includes(item.id));
      if (rest[1] === "restore") nodesOf(key).push(...rows.map(item => ({ ...item, deletedAt: null })));
      return mutate(body.ids);
    }
    return fail(404, `未模拟的微盘接口：${method} ${path}`);
  };
  const at8601 = () => new Date().toISOString();
  // 物品管理（v3.2.9）：内存版收纳服务端，`inventory_api` 按方法与路径分发。
  // 种子 `inventory: { supported: false }` 模拟旧服务端；`inventory.offline = true` 模拟连不上；
  // `inventory: { features: ["inventory.core"] }` 模拟不支持采购的服务端（v3.2.24 之前）。
  const inventory = (() => {
    const me = () => state.cloud.userId || "u-me";
    const iso = (offsetDays = 0) => new Date(Date.now() + offsetDays * 86400000).toISOString();
    const day = offsetDays => iso(offsetDays).slice(0, 10);
    let seq = 1;
    let uid = 1;
    const id = prefix => `${prefix}-0000-4000-8000-${String(uid++).padStart(12, "0")}`;
    const users = [
      { id: "u-me", username: "zhou", nickname: "周" },
      { id: "u-mom", username: "mom", nickname: "妈妈" },
      { id: "u-dad", username: "dad", nickname: "爸爸" },
      { id: "u-zhang", username: "zhang", nickname: "小张" },
      { id: "u-zheng", username: "zheng_ay", nickname: "郑阿姨" }
    ];
    const presets = [
      ["衣物鞋包", "shirt"], ["食品饮料", "cup"], ["药品保健", "pill"], ["证件文件", "file"], ["数码电器", "device"],
      ["工具五金", "tool"], ["日用品", "home"], ["美妆个护", "sparkle"], ["书籍文具", "book"], ["玩具母婴", "toy"],
      ["收藏纪念", "gift"], ["其他", "box"]
    ];
    const db = {
      supported: true,
      offline: false,
      spaces: [],
      members: [],
      invites: [],
      locations: [],
      categories: [],
      items: [],
      activities: [],
      purchases: [],
      features: ["inventory.core", "inventory.purchase", "inventory.purchase_family"],
      files: new Map(),
      todos: []
    };
    const nextSeq = space => {
      space.seq += 1;
      return space.seq;
    };
    const addSpace = (spaceId, kind, name, ownerId) => {
      const space = { id: spaceId, kind, name, ownerId, seq: 1, createdAt: iso(-20), deletedAt: null };
      db.spaces.push(space);
      db.members.push({ spaceId, userId: ownerId, role: "owner", joinedAt: iso(-20) });
      presets.forEach(([cname, icon], index) =>
        db.categories.push({ id: id("cat"), spaceId, name: cname, icon, sortOrder: (index + 1) * 10, seq: 1, deletedAt: null })
      );
      return space;
    };
    const addLocation = (spaceId, name, kind, parentId = null, sortOrder = 10) => {
      const row = {
        id: id("loc"), spaceId, parentId, name, kind, note: "", sortOrder, seq: 1,
        createdBy: "u-me", updatedBy: "u-me", createdAt: iso(-10), updatedAt: iso(-10), deletedAt: null, purgedAt: null
      };
      db.locations.push(row);
      return row;
    };
    const category = (spaceId, name) => db.categories.find(c => c.spaceId === spaceId && c.name === name)?.id ?? null;
    const addItem = (spaceId, name, patch = {}) => {
      const row = {
        id: id("item"), spaceId, locationId: null, categoryId: null, name, quantity: 1, unit: "", minQuantity: null,
        ownerUserId: null, status: "stored", tags: [], purchaseDate: null, price: null, expireDate: null, warrantyUntil: null,
        lentTo: null, lentDue: null, note: "", photos: [], seq: 1, createdBy: "u-me", updatedBy: "u-me",
        createdAt: iso(-5), updatedAt: iso(-1), deletedAt: null, purgedAt: null, ...patch
      };
      db.items.push(row);
      return row;
    };
    const addPurchase = (spaceId, name, patch = {}) => {
      const row = {
        id: id("buy"), spaceId, itemId: null, name, categoryId: null, quantity: 1, unit: "", estPrice: null, channel: "",
        link: "", locationId: null, assigneeUserId: null, needBy: null, note: "", source: "manual", status: "pending",
        receivedQuantity: null, paidAmount: null, purchaseDate: null, receivedAt: null, receivedBy: null, receivedItemId: null,
        familyEntryId: null, boughtAt: null, boughtBy: null, seq: 1, createdBy: "u-me", updatedBy: "u-me", createdAt: iso(-1), updatedAt: iso(-1), deletedAt: null, purgedAt: null,
        ...patch
      };
      db.purchases.push(row);
      return row;
    };
    const userName = userId => {
      const user = users.find(u => u.id === userId);
      return user ? user.nickname || user.username : "已删除账号";
    };
    const log = (spaceId, action, targetType, targetId, targetName, summary) =>
      db.activities.unshift({
        id: db.activities.length + 1, spaceId, actorId: me(), actorName: userName(me()), action, targetType,
        targetId, targetName, summary, createdAt: iso(0)
      });

    // ---- 示例数据：我家（家庭，3 人）+ 我的物品（个人） ----
    const seedData = seed.inventory?.empty
      ? null
      : (() => {
          const family = addSpace("space-family", "family", "我家", "u-me");
          db.members.push({ spaceId: family.id, userId: "u-mom", role: "member", joinedAt: iso(-19) });
          db.members.push({ spaceId: family.id, userId: "u-dad", role: "member", joinedAt: iso(-19) });
          const f = family.id;
          const living = addLocation(f, "客厅", "room", null, 10);
          const bed = addLocation(f, "主卧", "room", null, 20);
          addLocation(f, "厨房", "room", null, 30);
          const store = addLocation(f, "储藏室", "room", null, 40);
          const wardrobe = addLocation(f, "衣柜", "furniture", bed.id, 10);
          addLocation(f, "第二层", "area", wardrobe.id, 10);
          const medbox = addLocation(f, "药箱", "container", living.id, 10);
          const shelf = addLocation(f, "货架", "furniture", store.id, 10);
          addItem(f, "冬季被芯 220×240", { locationId: wardrobe.id, categoryId: category(f, "日用品"), quantity: 2, unit: "条", tags: ["冬季"], price: 699 });
          addItem(f, "羽绒服（黑）", { locationId: wardrobe.id, categoryId: category(f, "衣物鞋包"), ownerUserId: "u-mom" });
          addItem(f, "布洛芬缓释胶囊", { locationId: medbox.id, categoryId: category(f, "药品保健"), expireDate: day(-3) });
          const milk = addItem(f, "纯牛奶 250ml", { locationId: shelf.id, categoryId: category(f, "食品饮料"), quantity: 6, unit: "盒", expireDate: day(3) });
          const tissue = addItem(f, "抽纸", { locationId: shelf.id, categoryId: category(f, "日用品"), quantity: 2, unit: "包", minQuantity: 3 });
          addItem(f, "投影仪", { locationId: living.id, categoryId: category(f, "数码电器"), status: "lent", lentTo: "小王", lentDue: day(-5), ownerUserId: "u-me" });
          addItem(f, "笔记本充电器", { locationId: shelf.id, categoryId: category(f, "数码电器"), ownerUserId: "u-me" });
          // 采购（v3.2.24）：库存不足自动加入的、手动加的、本月已入库的。
          addPurchase(f, "抽纸", { itemId: tissue.id, categoryId: tissue.categoryId, quantity: 3, unit: "包", source: "lowstock", createdAt: iso(-2) });
          addPurchase(f, "洗衣液", { categoryId: category(f, "日用品"), unit: "瓶", estPrice: 39.9, channel: "京东", needBy: day(2), locationId: shelf.id });
          addPurchase(f, "纯牛奶 250ml", {
            itemId: milk.id, categoryId: milk.categoryId, quantity: 6, unit: "盒", channel: "盒马", status: "received",
            receivedQuantity: 6, paidAmount: 36, purchaseDate: day(0), receivedAt: iso(0), receivedBy: "u-mom", receivedItemId: milk.id
          });
          db.invites.push({ id: "inv-sent", spaceId: f, inviterId: "u-me", inviteeId: "u-zheng", status: "pending", createdAt: iso(-2), expiresAt: iso(5) });
          const personal = addSpace("space-personal", "personal", "我的物品", "u-me");
          addItem(personal.id, "护照", { categoryId: category(personal.id, "证件文件"), expireDate: day(29) });
          // 收到的邀请
          const other = addSpace("space-zhang", "family", "张家老宅", "u-zhang");
          db.invites.push({ id: "inv-recv", spaceId: other.id, inviterId: "u-zhang", inviteeId: "u-me", status: "pending", createdAt: iso(-1), expiresAt: iso(6) });
          log(f, "item.move", "item", null, "冬季被芯 220×240", "阳台 › 晾晒区 → 主卧 › 衣柜");
          return true;
        })();
    void seedData;
    Object.assign(db, seed.inventory ?? {});

    const isMember = (spaceId, userId = me()) => db.members.some(m => m.spaceId === spaceId && m.userId === userId);
    const liveSpace = spaceId => db.spaces.find(s => s.id === spaceId && !s.deletedAt);
    const spaceDto = space => ({
      id: space.id, kind: space.kind, name: space.name, ownerId: space.ownerId, seq: space.seq, createdAt: space.createdAt,
      myRole: db.members.find(m => m.spaceId === space.id && m.userId === me())?.role ?? "member",
      memberCount: db.members.filter(m => m.spaceId === space.id).length,
      itemCount: db.items.filter(i => i.spaceId === space.id && !i.deletedAt).length
    });
    const members = spaceId =>
      db.members
        .filter(m => m.spaceId === spaceId)
        .map(m => {
          const user = users.find(u => u.id === m.userId) ?? { username: m.userId, nickname: "" };
          return { userId: m.userId, username: user.username, nickname: user.nickname, role: m.role, joinedAt: m.joinedAt };
        });
    const strip = row => {
      const { spaceId: _space, purgedAt: _purged, ...rest } = row;
      return rest;
    };
    const inviteDto = invite => {
      const space = db.spaces.find(s => s.id === invite.spaceId);
      const invitee = users.find(u => u.id === invite.inviteeId);
      return {
        ...invite, spaceName: space?.name ?? "", memberCount: db.members.filter(m => m.spaceId === invite.spaceId).length,
        inviterName: userName(invite.inviterId), inviteeName: userName(invite.inviteeId), inviteeUsername: invitee?.username ?? ""
      };
    };
    const fail = (status, message) => ({ status, ok: false, body: { code: "ERR", message } });
    const ok = (body, status = 200) => ({ status, ok: true, body: body === undefined ? null : structuredClone(body) });
    const snapshot = space => ({
      space: spaceDto(space), members: members(space.id), seq: space.seq,
      locations: db.locations.filter(l => l.spaceId === space.id && !l.deletedAt).map(strip),
      categories: db.categories.filter(c => c.spaceId === space.id && !c.deletedAt).map(strip),
      items: db.items.filter(i => i.spaceId === space.id && !i.deletedAt).map(strip),
      ...(purchaseOn() ? { purchases: db.purchases.filter(p => p.spaceId === space.id && !p.deletedAt).map(strip) } : {})
    });
    const mutation = (seqValue, { locations = [], categories = [], items = [], purchases = [] } = {}) =>
      ok({
        seq: seqValue, locations: locations.map(strip), categories: categories.map(strip), items: items.map(strip),
        purchases: purchases.map(strip)
      });
    const purchaseOn = () => db.features.includes("inventory.purchase");
    /** 同服务端 `needs_restock`：设了库存提醒、没处理掉，已用完或数量不超过提醒值。 */
    const needsRestock = item =>
      item && item.minQuantity !== null && !item.deletedAt && item.status !== "disposed" && (item.status === "used_up" || item.quantity <= item.minQuantity);
    /** 从“不缺”变成“缺”时自动加入采购清单（已有待购买的不重复加）。 */
    const autoRestock = (spaceId, before, after, v) => {
      if (!purchaseOn() || needsRestock(before) || !needsRestock(after)) return [];
      if (db.purchases.some(p => p.itemId === after.id && p.status === "pending" && !p.deletedAt)) return [];
      const row = addPurchase(spaceId, after.name, {
        itemId: after.id, categoryId: after.categoryId, quantity: Math.max(1, Math.ceil(after.minQuantity)), unit: after.unit,
        estPrice: after.price, source: "lowstock", seq: v, createdAt: iso(0), updatedAt: iso(0)
      });
      log(spaceId, "purchase.auto", "item", after.id, after.name, "库存不足，自动加入采购清单");
      return [row];
    };
    const applyItem = (row, body) => {
      for (const [key, value] of Object.entries(body)) {
        if (key === "id") continue;
        row[key] = value;
      }
      if (row.status !== "lent") {
        row.lentTo = null;
        row.lentDue = null;
      }
    };

    const handle = (method, path, body) => {
      const [route, queryText = ""] = path.replace(/^inventory\//, "").split("?");
      const query = new URLSearchParams(queryText);
      const parts = route.split("/");
      if (route === "spaces" && method === "GET") {
        return ok({
          spaces: db.spaces.filter(s => !s.deletedAt && isMember(s.id)).sort((a, b) => (a.kind === "personal" ? -1 : b.kind === "personal" ? 1 : 0)).map(spaceDto),
          invites: db.invites.filter(i => i.inviteeId === me() && i.status === "pending").map(inviteDto)
        });
      }
      if (route === "spaces" && method === "POST") {
        const space = addSpace(body.id, "family", body.name, me());
        (body.rooms ?? []).forEach((room, index) => addLocation(space.id, room, "room", null, (index + 1) * 10));
        log(space.id, "space.create", "space", space.id, space.name, "创建了家庭");
        return ok(spaceDto(space), 201);
      }
      if (route === "users" && method === "GET") {
        const q = (query.get("q") ?? "").toLowerCase();
        const spaceId = query.get("spaceId");
        return ok(
          users
            .filter(u => u.id !== me() && q.length >= 2 && (u.username.includes(q) || u.nickname.includes(q)))
            .map(u => ({ ...u, member: isMember(spaceId, u.id), invited: db.invites.some(i => i.spaceId === spaceId && i.inviteeId === u.id && i.status === "pending") }))
        );
      }
      if (parts[0] === "invites") {
        const invite = db.invites.find(i => i.id === parts[1] && i.status === "pending");
        if (!invite) return fail(404, "邀请不存在或已失效");
        if (method === "DELETE") invite.status = "cancelled";
        else if (parts[2] === "accept") {
          invite.status = "accepted";
          db.members.push({ spaceId: invite.spaceId, userId: me(), role: "member", joinedAt: iso(0) });
          return ok(spaceDto(liveSpace(invite.spaceId)));
        } else invite.status = "declined";
        return ok(null, 204);
      }
      if (parts[0] !== "spaces") return fail(404, "未知接口");
      const space = liveSpace(parts[1]);
      if (!space || !isMember(space.id)) return fail(404, "空间不存在或你已不是成员");
      const sub = parts.slice(2).join("/");
      const s = space.id;
      if (sub === "" && method === "PATCH") {
        space.name = body.name;
        nextSeq(space);
        return ok(spaceDto(space));
      }
      if (sub === "" && method === "DELETE") {
        if (body?.confirmName !== space.name) return fail(400, "家庭名称不一致");
        space.deletedAt = iso(0);
        return ok(null, 204);
      }
      if (sub === "snapshot") return ok(snapshot(space));
      if (sub === "changes") {
        const after = Number(query.get("after") ?? 0);
        if (after > space.seq) return fail(410, "本机数据已过期，请重新加载");
        return ok({
          space: spaceDto(space), members: members(s), seq: space.seq,
          locations: db.locations.filter(l => l.spaceId === s && l.seq > after).map(strip),
          categories: db.categories.filter(c => c.spaceId === s && c.seq > after).map(strip),
          items: db.items.filter(i => i.spaceId === s && i.seq > after).map(strip),
          ...(purchaseOn() ? { purchases: db.purchases.filter(p => p.spaceId === s && p.seq > after).map(strip) } : {})
        });
      }
      if (sub === "members" && method === "GET") return ok(members(s));
      if (parts[2] === "members" && method === "DELETE") {
        db.members = db.members.filter(m => !(m.spaceId === s && m.userId === parts[3]));
        nextSeq(space);
        return ok(null, 204);
      }
      if (sub === "owner") {
        db.members.forEach(m => {
          if (m.spaceId === s) m.role = m.userId === body.userId ? "owner" : "member";
        });
        space.ownerId = body.userId;
        nextSeq(space);
        return ok(members(s));
      }
      if (sub === "invites" && method === "GET") return ok(db.invites.filter(i => i.spaceId === s && i.status === "pending").map(inviteDto));
      if (sub === "invites" && method === "POST") {
        const created = body.userIds.map(userId => {
          const invite = { id: id("inv"), spaceId: s, inviterId: me(), inviteeId: userId, status: "pending", createdAt: iso(0), expiresAt: iso(7) };
          db.invites.push(invite);
          return inviteDto(invite);
        });
        return ok(created, 201);
      }
      if (sub === "trash") {
        return ok({
          locations: db.locations.filter(l => l.spaceId === s && l.deletedAt && !l.purgedAt).map(strip),
          items: db.items.filter(i => i.spaceId === s && i.deletedAt && !i.purgedAt).map(strip)
        });
      }
      if (sub === "trash/purge") {
        for (const row of [...db.items, ...db.locations]) {
          if (row.spaceId === s && row.deletedAt && (body.all || body.itemIds?.includes(row.id) || body.locationIds?.includes(row.id))) row.purgedAt = iso(0);
        }
        return ok(null, 204);
      }
      if (sub.startsWith("activities")) {
        const target = query.get("targetId");
        return ok({ items: db.activities.filter(a => a.spaceId === s && (!target || a.targetId === target)).slice(0, 50), hasMore: false });
      }
      if (sub.startsWith("files/")) return fail(404, "照片不存在");
      // ---- 位置 ----
      if (sub === "locations" && method === "POST") {
        const v = nextSeq(space);
        const row = { ...addLocation(s, body.name, body.kind, body.parentId ?? null, 100), id: body.id, note: body.note ?? "", seq: v };
        db.locations[db.locations.length - 1] = row;
        log(s, "location.create", "location", row.id, row.name, "新建位置");
        return mutation(v, { locations: [row] });
      }
      if (sub === "locations/restore") {
        const v = nextSeq(space);
        const rows = db.locations.filter(l => body.ids.includes(l.id));
        rows.forEach(row => Object.assign(row, { deletedAt: null, seq: v }));
        return mutation(v, { locations: rows });
      }
      if (parts[2] === "locations") {
        const row = db.locations.find(l => l.id === parts[3] && l.spaceId === s && !l.deletedAt);
        if (!row) return fail(404, "位置不存在或已删除");
        const v = nextSeq(space);
        if (method === "PATCH") {
          Object.assign(row, body, { seq: v });
          return mutation(v, { locations: [row] });
        }
        const changedItems = db.items.filter(i => i.locationId === row.id && !i.deletedAt);
        const changedLocations = db.locations.filter(l => l.parentId === row.id && !l.deletedAt);
        changedItems.forEach(i => Object.assign(i, { locationId: row.parentId, seq: v }));
        changedLocations.forEach(l => Object.assign(l, { parentId: row.parentId, seq: v }));
        Object.assign(row, { deletedAt: iso(0), seq: v });
        return mutation(v, { locations: [row, ...changedLocations], items: changedItems });
      }
      // ---- 分类 ----
      if (sub === "categories" && method === "POST") {
        const v = nextSeq(space);
        const row = { id: body.id, spaceId: s, name: body.name, icon: body.icon, sortOrder: 200, seq: v, deletedAt: null };
        db.categories.push(row);
        return mutation(v, { categories: [row] });
      }
      if (parts[2] === "categories") {
        const row = db.categories.find(c => c.id === parts[3]);
        if (!row) return fail(404, "分类不存在");
        const v = nextSeq(space);
        if (method === "PATCH") Object.assign(row, body, { seq: v });
        else Object.assign(row, { deletedAt: iso(0), seq: v });
        return mutation(v, { categories: [row] });
      }
      // ---- 物品 ----
      if (sub === "items" && method === "POST") {
        if (body.status === "lent" && !body.lentTo) return fail(400, "借出时请填写借给谁");
        const v = nextSeq(space);
        const row = addItem(s, body.name, { ...body, seq: v, createdAt: iso(0), updatedAt: iso(0) });
        log(s, "item.create", "item", row.id, row.name, "新增");
        return mutation(v, { items: [row], purchases: autoRestock(s, null, row, v) });
      }
      if (sub === "items/batch") {
        const v = nextSeq(space);
        const rows = db.items.filter(i => body.ids.includes(i.id) && !i.deletedAt);
        const { ids: _ids, addTags = [], removeTags = [], ...patch } = body;
        const auto = [];
        rows.forEach(row => {
          const before = { ...row };
          applyItem(row, patch);
          auto.push(...autoRestock(s, before, row, v));
          row.tags = [...row.tags.filter(t => !removeTags.includes(t)), ...addTags.filter(t => !row.tags.includes(t))];
          row.seq = v;
          row.updatedAt = iso(0);
          log(s, "item.update", "item", row.id, row.name, "批量修改");
        });
        return mutation(v, { items: rows, purchases: auto });
      }
      if (sub === "items/delete" || sub === "items/restore") {
        const v = nextSeq(space);
        const rows = db.items.filter(i => body.ids.includes(i.id));
        rows.forEach(row => Object.assign(row, { deletedAt: sub === "items/delete" ? iso(0) : null, seq: v }));
        return mutation(v, { items: rows });
      }
      if (sub === "items/transfer") {
        const target = liveSpace(body.targetSpaceId);
        const v = nextSeq(space);
        const tv = nextSeq(target);
        const rows = db.items.filter(i => body.ids.includes(i.id) && !i.deletedAt);
        rows.forEach(row => {
          addItem(target.id, row.name, { ...row, id: id("item"), spaceId: target.id, locationId: body.targetLocationId ?? null, categoryId: null, ownerUserId: null, seq: tv });
          Object.assign(row, { deletedAt: iso(0), purgedAt: iso(0), seq: v });
        });
        return mutation(v, { items: rows });
      }
      if (parts[2] === "items" && method === "PATCH") {
        const row = db.items.find(i => i.id === parts[3] && !i.deletedAt);
        if (!row) return fail(404, "物品不存在或已删除");
        const next = { ...row };
        applyItem(next, body);
        if (next.status === "lent" && !next.lentTo) return fail(400, "借出时请填写借给谁");
        const v = nextSeq(space);
        const before = { ...row };
        Object.assign(row, next, { seq: v, updatedAt: iso(0) });
        log(s, body.locationId !== undefined && Object.keys(body).length === 1 ? "item.move" : "item.update", "item", row.id, row.name, Object.keys(body).join("、"));
        return mutation(v, { items: [row], purchases: autoRestock(s, before, row, v) });
      }
      // ---- 采购（v3.2.24） ----
      if (sub.startsWith("purchases") && !purchaseOn()) return fail(404, "未知接口");
      if (sub === "purchases" && method === "POST") {
        const existing = db.purchases.find(p => p.id === body.id);
        if (existing) return mutation(space.seq, { purchases: [existing] });
        if (!body.name?.trim()) return fail(400, "请填写名称");
        if (body.link && !/^https?:\/\/\S+$/i.test(body.link)) return fail(400, "商品链接须以 http:// 或 https:// 开头");
        const v = nextSeq(space);
        const row = addPurchase(s, body.name.trim(), { ...body, quantity: body.quantity ?? 1, seq: v, createdAt: iso(0), updatedAt: iso(0) });
        log(s, "purchase.create", "purchase", row.id, row.name, "加入采购清单");
        return mutation(v, { purchases: [row] });
      }
      if (sub === "purchases/delete") {
        const v = nextSeq(space);
        const rows = db.purchases.filter(p => p.spaceId === s && body.ids.includes(p.id) && !p.deletedAt);
        rows.forEach(row => Object.assign(row, { deletedAt: iso(0), purgedAt: iso(0), seq: v }));
        return mutation(v, { purchases: rows });
      }
      // 发到家庭待办与没买到（v3.2.28）；待办勾完成后由下面的 `familyDone` 标为已买到。
      if (sub === "purchases/family-todo") {
        const rows = db.purchases.filter(
          p => p.spaceId === s && body.ids.includes(p.id) && !p.deletedAt && p.status === "pending" && !p.boughtAt && !p.familyEntryId
        );
        if (!rows.length) return fail(400, "选中的东西已买到，或已经在家庭待办里");
        const names = rows.slice(0, 3).map(p => p.name).join("、");
        family.addTodo({
          id: body.id, title: `采购：${names}${rows.length > 3 ? ` 等 ${rows.length} 项` : ""}`,
          note: rows.map(p => `- [ ] ${p.name} ×${p.quantity}${p.unit}`).join("\n"),
          startDate: body.startDate, startTime: body.startTime, userIds: body.userIds
        });
        const v = nextSeq(space);
        rows.forEach(row => Object.assign(row, { familyEntryId: body.id, seq: v, updatedAt: iso(0) }));
        log(s, "purchase.family", "purchase", body.id, `采购：${names}`, `${rows.length} 项发到家庭待办`);
        return mutation(v, { purchases: rows });
      }
      if (sub === "purchases/not-bought") {
        const v = nextSeq(space);
        const rows = db.purchases.filter(p => p.spaceId === s && body.ids.includes(p.id) && p.status === "pending" && p.boughtAt);
        rows.forEach(row => Object.assign(row, { familyEntryId: null, boughtAt: null, boughtBy: null, seq: v, updatedAt: iso(0) }));
        return mutation(v, { purchases: rows });
      }
      if (sub === "purchases/receive") {
        const v = nextSeq(space);
        const date = body.purchaseDate ?? day(0);
        const purchases = [];
        const items = [];
        for (const entry of body.entries) {
          const row = db.purchases.find(p => p.id === entry.id && p.spaceId === s && !p.deletedAt);
          if (!row) return fail(404, "采购项不存在或已删除");
          if (row.status === "received") continue;
          const quantity = entry.quantity ?? row.quantity;
          const price = entry.paidAmount === undefined ? null : Math.round((entry.paidAmount / quantity) * 100) / 100;
          let item = row.itemId ? db.items.find(i => i.id === row.itemId && !i.deletedAt) : null;
          if (item) {
            item.quantity = Math.round((item.quantity + quantity) * 100) / 100;
            item.purchaseDate = date;
            if (price !== null) item.price = price;
            if (entry.expireDate) item.expireDate = entry.expireDate;
            if (item.status === "used_up") item.status = "stored";
            if ("locationId" in entry) item.locationId = entry.locationId;
            Object.assign(item, { seq: v, updatedAt: iso(0) });
          } else {
            item = addItem(s, row.name, {
              quantity, unit: row.unit, categoryId: row.categoryId, purchaseDate: date, price, expireDate: entry.expireDate ?? null,
              locationId: "locationId" in entry ? entry.locationId : row.locationId, seq: v, createdAt: iso(0), updatedAt: iso(0)
            });
          }
          items.push(item);
          Object.assign(row, {
            status: "received", receivedQuantity: quantity, paidAmount: entry.paidAmount ?? null, purchaseDate: date,
            receivedAt: iso(0), receivedBy: me(), receivedItemId: item.id, seq: v, updatedAt: iso(0)
          });
          purchases.push(row);
          log(s, "item.purchase", "item", item.id, item.name, `采购入库 +${quantity}${row.unit}`);
        }
        return mutation(v, { items, purchases });
      }
      if (parts[2] === "purchases" && method === "PATCH") {
        const row = db.purchases.find(p => p.id === parts[3] && p.spaceId === s && !p.deletedAt);
        if (!row) return fail(404, "采购项不存在或已删除");
        const allowed = ["paidAmount", "purchaseDate", "channel", "note"];
        if (row.status === "received" && Object.keys(body).some(key => !allowed.includes(key))) {
          return fail(400, "已入库的采购只能修改实付、购买日期、渠道与备注");
        }
        const v = nextSeq(space);
        Object.assign(row, body, { seq: v, updatedAt: iso(0) });
        log(s, "purchase.update", "purchase", row.id, row.name, "修改了采购");
        return mutation(v, { purchases: [row] });
      }
      return fail(404, `未模拟的收纳接口：${method} ${path}`);
    };

    return {
      db,
      status: () => {
        const cloud = state.cloud.mode === "cloud" && !!state.cloud.loggedIn;
        return {
          cloud,
          userId: cloud ? me() : "",
          userName: cloud ? state.cloud.nickname || state.cloud.username : "",
          online: cloud && !db.offline,
          supported: cloud && !db.offline && db.supported,
          photoMaxBytes: 2 * 1024 * 1024,
          features: cloud && !db.offline && db.supported ? [...db.features] : []
        };
      },
      api: ({ method, path, body }) => {
        if (db.offline) throw new Error("网络请求失败");
        // 与真实 invoke 一样按 JSON 传参（请求体里可能是 Vue 的响应式对象）。
        return handle(method, path, JSON.parse(JSON.stringify(body ?? {})));
      },
      /** 家庭待办勾完成 / 取消完成（v3.2.28）：清单里还没入库的标为已买到 / 恢复待购买。 */
      familyDone: (entryId, done, userId) => {
        const rows = db.purchases.filter(p => p.familyEntryId === entryId && p.status === "pending" && !p.deletedAt);
        if (!rows.length) return;
        const space = liveSpace(rows[0].spaceId);
        const v = nextSeq(space);
        rows.forEach(row => Object.assign(row, { boughtAt: done ? iso(0) : null, boughtBy: done ? userId : null, seq: v }));
        emit("inventory-changed", { spaceId: space.id, seq: v, kind: "data" });
      },
      emitChange: (spaceId, kind = "data") => emit("inventory-changed", { spaceId, seq: (liveSpace(spaceId)?.seq ?? 0) + 1, kind })
    };
  })();
  // ---- 家庭日历（v3.2.27） ----
  // 内存版：一个家庭（与物品管理的家庭同 ID），`family_api` 按方法与路径分发，写入后发 `family-changed`。
  // `family.db.offline` 模拟断网，`supported: false` 模拟旧服务端，`checked: false` 模拟还没核对过。
  const family = (() => {
    const pad = n => String(n).padStart(2, "0");
    const ymd = date => `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
    const toDate = key => new Date(...key.split("-").map((part, index) => Number(part) - (index === 1 ? 1 : 0)));
    const add = (key, days) => {
      const date = toDate(key);
      date.setDate(date.getDate() + days);
      return ymd(date);
    };
    const day = (offset = 0) => add(ymd(new Date()), offset);
    const diff = (from, to) => Math.round((toDate(to) - toDate(from)) / 86400000);
    const iso = (minutes = 0) => new Date(Date.now() + minutes * 60000).toISOString();
    const spaceId = "space-family";
    let nextId = 100;
    const person = (id, userId, name, color) => ({ id, userId, name, color, leftAt: null, seq: 1, deletedAt: null });
    const entry = (id, kind, title, extra = {}) => ({
      id, kind, title, location: "", note: "", noteRev: 0, startDate: null, startTime: null, endDate: null, endTime: null, rule: null,
      skippedDates: [], people: [], peopleChangedAt: null, peopleChangedBy: null, reminders: [], scheduleChangedAt: iso(-1440), seq: 1,
      createdBy: "p-mom", updatedBy: "p-mom", createdAt: iso(-1440), updatedAt: iso(-1440), deletedAt: null, ...extra
    });
    const rule = (freq, weekdays = [], interval = 1) => ({ freq, interval, weekdays, until: null });
    const db = {
      supported: true,
      checked: true,
      offline: false,
      muted: [],
      people: [
        person("p-me", "u-me", "周", "blue"),
        person("p-mom", "u-mom", "妈妈", "rose"),
        person("p-kid", null, "小明", "green")
      ],
      entries: [
        entry("e-tooth", "event", "带小明看牙", { startDate: day(), startTime: "15:00", endTime: "16:30", location: "口腔医院", people: ["p-mom", "p-kid"], reminders: [30] }),
        entry("e-trip", "event", "去外婆家", { startDate: day(2), endDate: day(4), people: ["p-me", "p-mom", "p-kid"], reminders: [-540] }),
        entry("e-class", "event", "游泳课", { startDate: day(-14), startTime: "17:00", endTime: "18:00", rule: rule("weekly", [((toDate(day()).getDay() + 6) % 7) + 1]), people: ["p-kid"], reminders: [60] }),
        entry("e-trash", "todo", "倒垃圾", { startDate: day(-5), startTime: "20:00", rule: rule("daily"), reminders: [0] }),
        entry("e-power", "todo", "交电费", { startDate: day(-1), people: ["p-me"], reminders: [-540], note: "户号在冰箱上" }),
        entry("e-shelf", "todo", "装书架", { people: ["p-me"] }),
        entry("e-milk", "todo", "买牛奶", { startDate: day(-2) })
      ],
      completions: [
        { entryId: "e-milk", occurrence: "once", doneBy: "p-mom", doneAt: iso(-600), seq: 1 },
        { entryId: "e-trash", occurrence: day(-1), doneBy: "p-me", doneAt: iso(-1500), seq: 1 }
      ],
      activities: [
        { id: 2, actorName: "妈妈", action: "entry.complete", targetId: "e-milk", targetName: "买牛奶", summary: "完成了", createdAt: iso(-600) },
        { id: 1, actorName: "妈妈", action: "entry.create", targetId: "e-tooth", targetName: "带小明看牙", summary: "添加了日程 · 今天 15:00", createdAt: iso(-1440) }
      ],
      seq: 10
    };
    Object.assign(db, seed.family ?? {});
    const isCloud = () => state.cloud.mode === "cloud" && state.cloud.loggedIn;
    const live = () => db.entries.filter(item => !item.deletedAt);
    const matches = (item, key) => {
      if (!item.startDate || key < item.startDate || (item.rule?.until && key > item.rule.until)) return false;
      if (!item.rule) return key === item.startDate;
      if (item.skippedDates.includes(key)) return false;
      const [start, date] = [toDate(item.startDate), toDate(key)];
      switch (item.rule.freq) {
        case "daily":
          return true;
        case "weekly":
          return item.rule.weekdays.includes(((date.getDay() + 6) % 7) + 1);
        case "monthly":
          return date.getDate() === start.getDate();
        default:
          return date.getDate() === start.getDate() && date.getMonth() === start.getMonth();
      }
    };
    const doneOf = (entryId, occurrence) => db.completions.find(row => row.entryId === entryId && row.occurrence === occurrence && row.doneAt);
    const targets = item => {
      const reachable = db.people.filter(p => p.userId && !p.leftAt && !p.deletedAt);
      const chosen = reachable.filter(p => item.people.includes(p.id));
      return (chosen.length ? chosen : reachable).map(p => p.userId);
    };
    const mine = item => targets(item).includes("u-me");
    const occurrences = (from, to) =>
      live().flatMap(item => {
        const span = item.startDate && item.endDate ? diff(item.startDate, item.endDate) : 0;
        const rows = [];
        for (let key = add(from, -span); key <= to; key = add(key, 1)) {
          if (!matches(item, key)) continue;
          const occurrence = item.rule ? key : "once";
          const done = doneOf(item.id, occurrence);
          rows.push({
            spaceId, entryId: item.id, occurrence, startDate: key, endDate: add(key, span), doneBy: done?.doneBy ?? null, doneAt: done?.doneAt ?? null,
            missed: item.kind === "todo" && !!item.rule && !done && key < day(), remindAt: [], mine: mine(item)
          });
        }
        return rows;
      });
    const todos = () =>
      live().filter(item => item.kind === "todo").flatMap(item => {
        const row = (occurrence, date) => ({
          spaceId, entryId: item.id, occurrence, date,
          overdue: !!date && (date < day() || (date === day() && !!item.startTime && item.startTime < `${pad(new Date().getHours())}:${pad(new Date().getMinutes())}`)),
          mine: mine(item)
        });
        if (!item.rule) return doneOf(item.id, "once") ? [] : [row("once", item.startDate)];
        const due = [0, -1, -2, -3, -4, -5, -6, -7].map(day).find(key => matches(item, key));
        if (due && !doneOf(item.id, due)) return [row(due, due)];
        const next = Array.from({ length: 60 }, (_, index) => day(index + 1)).find(key => matches(item, key) && !doneOf(item.id, key));
        return next ? [row(next, next)] : [];
      });
    const status = () => ({
      cloud: isCloud(), userId: "u-me", userName: "周", online: isCloud() && !db.offline,
      supported: db.checked ? db.supported : null, checked: db.checked
    });
    const board = () => ({
      spaceId, spaceName: "我家", me: "p-me", seq: db.seq, people: db.people, entries: live(),
      completions: db.completions.filter(row => live().some(item => item.id === row.entryId))
    });
    const stateOf = () => structuredClone({
      status: status(), boards: isCloud() && db.supported && !db.empty ? [board()] : [], todos: isCloud() && db.supported ? todos() : [], muted: db.muted
    });
    const fail = (code, message, extra = {}) => ({ status: code, ok: false, body: { code: "ERR", message, ...extra } });
    const ok = body => ({ status: 200, ok: true, body: structuredClone(body) });
    const act = (action, item, summary) =>
      db.activities.unshift({ id: nextId++, actorName: "周", action, targetId: item.id, targetName: item.title ?? item.name, summary, createdAt: iso() });
    const commit = (rows = {}) => {
      db.seq += 1;
      emit("family-changed", spaceId);
      return ok({ seq: db.seq, people: [], entries: [], completions: [], ...rows });
    };
    const apply = (item, patch) => {
      const { noteRev, ...fields } = patch;
      if (fields.note !== undefined && fields.note !== item.note) {
        if (noteRev !== item.noteRev) return false;
        item.noteRev += 1;
      }
      Object.assign(item, fields, { updatedBy: "p-me", updatedAt: iso() });
      return true;
    };
    const api = ({ method, path, body: raw }) => {
      if (db.offline) throw new Error("无法连接到服务器");
      const body = JSON.parse(JSON.stringify(raw ?? {}));
      const [route, query = ""] = path.split("?");
      const parts = route.split("/").slice(3);
      if (parts[0] === "trash") return ok({ entries: db.entries.filter(item => item.deletedAt) });
      if (parts[0] === "activities") {
        const before = Number(new URLSearchParams(query).get("before") ?? Infinity);
        const rows = db.activities.filter(item => item.id < before);
        return ok({ activities: rows.slice(0, 50), hasMore: rows.length > 50 });
      }
      if (parts[0] === "people") {
        if (method === "POST") {
          const added = { ...person(body.id, null, body.name, body.color), seq: db.seq };
          db.people.push(added);
          return commit({ people: [added] });
        }
        const found = db.people.find(item => item.id === parts[1]);
        if (!found) return fail(404, "家人不存在");
        if (method === "DELETE") found.deletedAt = iso();
        else Object.assign(found, body);
        return commit({ people: [found] });
      }
      if (parts[0] !== "entries") return fail(404, "未知接口");
      if (parts.length === 1) {
        const existing = db.entries.find(item => item.id === body.id);
        const added = existing ?? entry(body.id, body.kind, body.title, { ...body, createdBy: "p-me", updatedBy: "p-me", createdAt: iso(), updatedAt: iso() });
        if (!existing) db.entries.push(added);
        act("entry.create", added, `添加了${added.kind === "event" ? "日程" : "待办"}`);
        return commit({ entries: [added] });
      }
      const item = db.entries.find(value => value.id === parts[1]);
      if (!item) return fail(404, "内容不存在");
      const conflict = () => fail(409, "备注刚被别人改过", { code: "NOTE_CONFLICT", entry: item });
      if (parts.length === 2) {
        if (!apply(item, body)) return conflict();
        act("entry.update", item, "修改了内容");
        return commit({ entries: [item] });
      }
      if (parts[2] === "split") {
        const span = item.endDate ? diff(item.startDate, item.endDate) : 0;
        const single = { ...structuredClone(item), id: body.id, rule: null, skippedDates: [], startDate: body.occurrence, endDate: span ? add(body.occurrence, span) : null };
        if (!apply(single, body.patch)) return conflict();
        item.skippedDates.push(body.occurrence);
        db.entries.push(single);
        act("entry.split", single, "只改这次");
        return commit({ entries: [item, single] });
      }
      if (parts[2] === "delete") {
        const all = body.scope === "all" || (body.scope === "after" && body.occurrence === item.startDate);
        if (all) item.deletedAt = iso();
        else if (body.scope === "one") item.skippedDates.push(body.occurrence);
        else item.rule = { ...item.rule, until: add(body.occurrence, -1) };
        act("entry.delete", item, "删除了");
        return commit({ entries: [item] });
      }
      if (parts[2] === "restore") {
        if (body.occurrence) item.skippedDates = item.skippedDates.filter(key => key !== body.occurrence);
        else item.deletedAt = null;
        act("entry.restore", item, "恢复了");
        return commit({ entries: [item] });
      }
      let row = db.completions.find(value => value.entryId === item.id && value.occurrence === body.occurrence);
      if (!row) db.completions.push((row = { entryId: item.id, occurrence: body.occurrence, doneBy: null, doneAt: null, seq: db.seq }));
      Object.assign(row, body.done ? { doneBy: "p-me", doneAt: iso() } : { doneBy: null, doneAt: null });
      inventory.familyDone(item.id, body.done, "u-me");
      act(body.done ? "entry.complete" : "entry.reopen", item, body.done ? "完成了" : "取消了完成");
      return commit({ completions: [row] });
    };
    // 便签：窗口状态按内容 ID 存，`{ open, visible, pinned, color }`。
    const stickies = db.stickies ?? {};
    const sticky = id => (stickies[id] ??= { open: false, visible: false, pinned: false, color: "" });
    const card = (item, occurrence) => {
      const row = todos().find(value => value.entryId === item.id && (item.rule || value.occurrence === "once"));
      const people = db.people.filter(p => item.people.includes(p.id));
      return {
        spaceId, spaceName: "我家", entryId: item.id, title: item.title, note: item.note, noteRev: item.noteRev,
        occurrence: row?.occurrence ?? null, date: row?.date ?? null, time: item.startTime, overdue: row?.overdue ?? false,
        repeating: !!item.rule, mine: mine(item), who: people.map(p => (p.userId === "u-me" ? "我" : p.name)).join("、") || "全家",
        color: people[0]?.color ?? "slate", createdAt: item.createdAt, updatedAt: item.updatedAt,
        updatedBy: db.people.find(p => p.id === item.updatedBy)?.name ?? "", done: !!occurrence && !!doneOf(item.id, occurrence)
      };
    };
    const cards = () => (isCloud() && db.supported ? live().filter(item => item.kind === "todo").map(item => card(item)) : []);
    const setSticky = (id, patch) => {
      Object.assign(sticky(id), patch);
      emit("sticky-note-changed", id);
    };
    const notes = {
      todos: () => ({
        online: status().online, multiple: false,
        items: cards().filter(item => item.mine && item.occurrence && (!item.repeating || item.date <= day()))
          .sort((a, b) => `${a.date ?? "9999"}${a.time ?? ""}`.localeCompare(`${b.date ?? "9999"}${b.time ?? ""}`))
      }),
      list: () => cards()
        .filter(item => sticky(item.entryId).open || (item.mine && item.occurrence && item.note.trim()))
        .map(item => ({ ...item, isOpen: sticky(item.entryId).open, visible: sticky(item.entryId).visible, stickyColor: sticky(item.entryId).color })),
      get: ({ entryId, occurrence }) => {
        const item = live().find(value => value.id === entryId);
        return item ? { ...card(item, occurrence), online: status().online, pinned: sticky(entryId).pinned, stickyColor: sticky(entryId).color } : null;
      },
      open: ({ entryId }) => setSticky(entryId, { open: true, visible: true }),
      close: ({ entryId }) => setSticky(entryId, { open: false, visible: false }),
      pin: ({ entryId, pinned }) => setSticky(entryId, { pinned }),
      color: ({ entryId, color }) => setSticky(entryId, { color })
    };
    return {
      db, status, state: stateOf, occurrences, api, day, notes, stickies,
      /** 由采购生成的待办（v3.2.28）。 */
      addTodo: ({ userIds, ...todo }) => {
        const added = entry(todo.id, "todo", todo.title, {
          ...todo, people: db.people.filter(p => userIds.includes(p.userId)).map(p => p.id), createdBy: "p-me", updatedBy: "p-me", createdAt: iso(), updatedAt: iso()
        });
        db.entries.push(added);
        act("entry.create", added, "从采购清单添加了待办");
        db.seq += 1;
        emit("family-changed", spaceId);
      },
      setMuted: (id, muted) => (db.muted = muted ? [...new Set([...db.muted, id])] : db.muted.filter(item => item !== id)),
      /** 模拟别人的改动：改完 `db` 后调用。 */
      changed: () => {
        db.seq += 1;
        emit("family-changed", spaceId);
      }
    };
  })();
  // 阅读成长（v3.2.14）：内存版服务端，`reading_api` 按方法与路径分发。
  // 种子 `reading: { supported: false }` 模拟旧服务端；`reading.offline = true` 模拟连不上。
  const reading = (() => {
    const me = () => state.cloud.userId || "u-me";
    const users = [
      { id: "u-me", username: "zhou", nickname: "周" },
      { id: "u-mom", username: "mom", nickname: "妈妈" },
      { id: "u-dad", username: "dad", nickname: "爸爸" },
      { id: "u-zhang", username: "zhang", nickname: "小张" }
    ];
    const userName = id => {
      const user = users.find(u => u.id === id);
      return user ? user.nickname || user.username : "已删除账号";
    };
    const pad = n => String(n).padStart(2, "0");
    // 年初几天里“几天前读完”会落到去年，书墙只列今年的。
    const daysIntoYear = Math.floor((Date.now() - new Date(new Date().getFullYear(), 0, 1).getTime()) / 86_400_000);
    const day = (offset = 0) => {
      const date = new Date();
      date.setDate(date.getDate() + offset);
      return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
    };
    const iso = () => new Date().toISOString();
    const monthStart = `${day().slice(0, 7)}-01`;
    const monthEnd = (() => {
      const d = new Date();
      const last = new Date(d.getFullYear(), d.getMonth() + 1, 0);
      return `${last.getFullYear()}-${pad(last.getMonth() + 1)}-${pad(last.getDate())}`;
    })();
    const db = {
      supported: true,
      offline: false,
      readers: [
        { id: "r-me", kind: "self", name: "周", color: "green", birthYear: null, selfUserId: "u-me", ownerId: "u-me", version: 3, createdAt: iso() },
        { id: "r-kid", kind: "managed", name: "朵朵", color: "rose", birthYear: Number(day().slice(0, 4)) - 8, selfUserId: null, ownerId: "u-me", version: 5, createdAt: iso() }
      ],
      managers: [
        { readerId: "r-me", userId: "u-me", role: "owner", joinedAt: iso() },
        { readerId: "r-kid", userId: "u-me", role: "owner", joinedAt: iso() },
        { readerId: "r-kid", userId: "u-mom", role: "manager", joinedAt: iso() }
      ],
      invites: [
        { id: "inv-1", kind: "plan_for", readerId: "r-me", fromUserId: "u-zhang", toUserId: "u-me", status: "pending", createdAt: iso(), expiresAt: iso() }
      ],
      books: [
        { id: "b-1", readerId: "r-kid", title: "小王子", author: "圣埃克苏佩里", totalPages: 120, category: "children", status: "reading", startedOn: day(-3), finishedOn: null, rating: null, review: "", cover: null, createdBy: "u-me", createdAt: iso(), updatedAt: iso() },
        { id: "b-2", readerId: "r-kid", title: "窗边的小豆豆", author: "黑柳彻子", totalPages: null, category: "children", status: "want", startedOn: null, finishedOn: null, rating: null, review: "", cover: null, createdBy: "u-me", createdAt: iso(), updatedAt: iso() },
        { id: "b-3", readerId: "r-kid", title: "猜猜我有多爱你", author: "", totalPages: null, category: "picture", status: "finished", startedOn: day(-10), finishedOn: day(-Math.min(5, daysIntoYear)), rating: 5, review: "", cover: null, createdBy: "u-me", createdAt: iso(), updatedAt: iso() }
      ],
      plans: [
        { id: "p-1", readerId: "r-kid", title: "本月书单", period: "month", startDate: monthStart, endDate: monthEnd, dailyMinutes: 20, weeklyDays: null, books: [{ bookId: "b-1" }, { bookId: "b-2" }], note: "", createdBy: "u-me", createdAt: iso(), updatedAt: iso() }
      ],
      logs: [
        { id: "l-1", readerId: "r-kid", bookId: "b-1", bookTitle: "小王子", readOn: day(-1), minutes: 20, pageTo: 30, note: "喜欢狐狸", together: true, recordedBy: "u-mom", createdAt: iso() },
        { id: "l-2", readerId: "r-kid", bookId: "b-1", bookTitle: "小王子", readOn: day(-2), minutes: 15, pageTo: 18, note: "", together: false, recordedBy: "u-me", createdAt: iso() }
      ],
      activities: [{ id: 1, readerId: "r-kid", actorId: "u-mom", actorName: "妈妈", summary: "记录了阅读《小王子》20 分钟（亲子共读）", createdAt: iso() }],
      reminders: []
    };
    Object.assign(db, seed.reading ?? {});
    const fail = (status, message) => ({ status, ok: false, body: { code: "ERR", message } });
    const ok = (body, status = 200) => ({ status, ok: true, body: body === undefined ? null : structuredClone(body) });
    const isManager = (readerId, userId = me()) => db.managers.some(m => m.readerId === readerId && m.userId === userId);
    const readerDto = reader => ({
      ...reader,
      myRole: db.managers.find(m => m.readerId === reader.id && m.userId === me())?.role ?? "manager",
      lastReadOn: db.logs.filter(l => l.readerId === reader.id).map(l => l.readOn).sort().pop() ?? null
    });
    const inviteDto = invite => {
      const to = users.find(u => u.id === invite.toUserId);
      return {
        ...invite, readerName: db.readers.find(r => r.id === invite.readerId)?.name ?? "",
        fromName: userName(invite.fromUserId), toName: userName(invite.toUserId), toUsername: to?.username ?? ""
      };
    };
    const strip = row => {
      const { readerId: _reader, ...rest } = row;
      return rest;
    };
    const bump = readerId => {
      const reader = db.readers.find(r => r.id === readerId);
      reader.version += 1;
      return { version: reader.version };
    };
    const activity = (readerId, summary) =>
      db.activities.unshift({ id: db.activities.length + 1, readerId, actorId: me(), actorName: userName(me()), summary, createdAt: iso() });
    const snapshot = reader => ({
      reader: readerDto(reader),
      managers: db.managers.filter(m => m.readerId === reader.id).map(m => {
        const user = users.find(u => u.id === m.userId);
        return { userId: m.userId, username: user?.username ?? m.userId, nickname: user?.nickname ?? "", role: m.role, joinedAt: m.joinedAt };
      }),
      invites: db.invites.filter(i => i.readerId === reader.id && i.status === "pending").map(inviteDto),
      books: db.books.filter(b => b.readerId === reader.id).map(strip),
      plans: db.plans.filter(p => p.readerId === reader.id).map(p => ({ ...strip(p), createdByName: userName(p.createdBy) })),
      logs: db.logs
        .filter(l => l.readerId === reader.id)
        .sort((a, b) => b.readOn.localeCompare(a.readOn))
        .map(l => ({ ...strip(l), recordedByName: userName(l.recordedBy) })),
      logsSince: day(-400),
      activities: db.activities.filter(a => a.readerId === reader.id).map(strip)
    });
    const handle = (method, path, body) => {
      const [route, queryText = ""] = path.replace(/^reading\//, "").split("?");
      const query = new URLSearchParams(queryText);
      const parts = route.split("/");
      if (route === "readers" && method === "GET") {
        return ok({
          readers: db.readers.filter(r => isManager(r.id)).map(readerDto),
          invites: db.invites.filter(i => i.toUserId === me() && i.status === "pending").map(inviteDto),
          sent: db.invites.filter(i => i.fromUserId === me() && i.kind === "plan_for" && i.status === "pending").map(inviteDto)
        });
      }
      if (route === "readers" && method === "POST") {
        const reader = { id: body.id, kind: "managed", name: body.name, color: body.color ?? "green", birthYear: body.birthYear ?? null, selfUserId: null, ownerId: me(), version: 1, createdAt: iso() };
        db.readers.push(reader);
        db.managers.push({ readerId: reader.id, userId: me(), role: "owner", joinedAt: iso() });
        return ok(readerDto(reader), 201);
      }
      if (route === "users" && method === "GET") {
        const q = (query.get("q") ?? "").trim();
        return ok(users.filter(u => u.id !== me() && (u.username.includes(q) || u.nickname.includes(q))).map(u => ({ ...u, manager: false, invited: false })));
      }
      if (route === "plan-requests" && method === "POST") {
        const invite = { id: `inv-${Date.now()}`, kind: "plan_for", readerId: `r-${body.userId}`, fromUserId: me(), toUserId: body.userId, status: "pending", createdAt: iso(), expiresAt: iso() };
        if (!db.readers.some(r => r.id === invite.readerId)) {
          db.readers.push({ id: invite.readerId, kind: "self", name: userName(body.userId), color: "green", birthYear: null, selfUserId: body.userId, ownerId: body.userId, version: 1, createdAt: iso() });
        }
        db.invites.push(invite);
        return ok(inviteDto(invite), 201);
      }
      if (parts[0] === "invites") {
        const invite = db.invites.find(i => i.id === parts[1] && i.status === "pending");
        if (!invite) return fail(404, "邀请不存在或已失效");
        if (parts[2] === "accept") {
          invite.status = "accepted";
          const grantee = invite.kind === "plan_for" ? invite.fromUserId : invite.toUserId;
          db.managers.push({ readerId: invite.readerId, userId: grantee, role: "manager", joinedAt: iso() });
          bump(invite.readerId);
          return ok(readerDto(db.readers.find(r => r.id === invite.readerId)));
        }
        invite.status = parts[2] === "decline" ? "declined" : "cancelled";
        return ok(null, 204);
      }
      if (parts[0] !== "readers") return fail(404, "未知接口");
      const reader = db.readers.find(r => r.id === parts[1]);
      if (!reader || !isManager(reader.id)) return fail(404, "读者不存在或你已不是管理人");
      const sub = parts[2];
      if (!sub) {
        if (method === "PATCH") {
          Object.assign(reader, body);
          bump(reader.id);
          return ok(readerDto(reader));
        }
        if (method === "DELETE") {
          db.readers = db.readers.filter(r => r.id !== reader.id);
          db.managers = db.managers.filter(m => m.readerId !== reader.id);
          return ok(null, 204);
        }
      }
      if (sub === "snapshot") return ok(snapshot(reader));
      if (sub === "logs" && method === "GET") {
        const year = query.get("year");
        return ok({ year: Number(year), logs: snapshot(reader).logs.filter(l => l.readOn.startsWith(`${year}-`)) });
      }
      if (sub === "invites" && method === "POST") {
        for (const userId of body.userIds) {
          db.invites.push({ id: `inv-${Date.now()}-${userId}`, kind: "manage", readerId: reader.id, fromUserId: me(), toUserId: userId, status: "pending", createdAt: iso(), expiresAt: iso() });
        }
        bump(reader.id);
        return ok(db.invites.filter(i => i.readerId === reader.id && i.status === "pending").map(inviteDto), 201);
      }
      if (sub === "managers" && method === "DELETE") {
        db.managers = db.managers.filter(m => !(m.readerId === reader.id && m.userId === parts[3]));
        bump(reader.id);
        return ok(null, 204);
      }
      const tables = { books: "books", plans: "plans", logs: "logs" };
      const table = tables[sub];
      if (!table) return fail(404, "未知接口");
      if (method === "POST") {
        const row = { ...body, readerId: reader.id, createdBy: me(), createdAt: iso(), updatedAt: iso() };
        if (table === "books") Object.assign(row, { author: body.author ?? "", totalPages: body.totalPages ?? null, category: body.category ?? "other", status: body.status ?? "want", startedOn: body.startedOn ?? null, finishedOn: body.finishedOn ?? (body.status === "finished" ? day() : null), rating: body.rating ?? null, review: body.review ?? "", cover: body.cover ?? null });
        if (table === "plans") Object.assign(row, { books: body.books ?? [], note: body.note ?? "" });
        if (table === "logs") {
          const book = db.books.find(b => b.id === body.bookId && b.readerId === reader.id);
          Object.assign(row, { bookId: book?.id ?? null, bookTitle: book?.title ?? "", recordedBy: me(), pageTo: body.pageTo ?? null, note: body.note ?? "" });
          delete row.finishBook;
          if (book && body.finishBook) Object.assign(book, { status: "finished", finishedOn: body.readOn });
          else if (book && book.status === "want") Object.assign(book, { status: "reading", startedOn: body.readOn });
          activity(reader.id, book ? `记录了阅读《${book.title}》${body.minutes} 分钟` : `记录了自由阅读 ${body.minutes} 分钟`);
        }
        db[table].push(row);
        return ok(bump(reader.id), 201);
      }
      const row = db[table].find(r => r.id === parts[3] && r.readerId === reader.id);
      if (!row) return fail(404, "不存在");
      if (method === "PATCH") {
        Object.assign(row, body, { updatedAt: iso() });
        if (table === "books" && body.status === "finished" && !row.finishedOn) row.finishedOn = day();
        return ok(bump(reader.id));
      }
      if (method === "DELETE") {
        db[table] = db[table].filter(r => r !== row);
        return ok(bump(reader.id));
      }
      return fail(405, "不支持");
    };
    return {
      db,
      status: () => {
        const cloud = state.cloud.mode === "cloud" && state.cloud.loggedIn;
        return {
          cloud,
          userId: cloud ? me() : "",
          userName: cloud ? userName(me()) : "",
          online: cloud && !db.offline,
          supported: cloud && !db.offline && db.supported
        };
      },
      api: ({ method, path, body }) => {
        if (db.offline) throw new Error("网络请求失败");
        return handle(method, path, JSON.parse(JSON.stringify(body ?? {})));
      },
      emitChange: (readerId, kind = "data") =>
        emit("reading-changed", { readerId, version: (db.readers.find(r => r.id === readerId)?.version ?? 0) + 1, kind })
    };
  })();
  // 扫码登录（v3.2.7）：测试往 `qr.queue` 里放状态，轮询依次取出；队列为空时等一会儿再原样返回。
  const qr = { queue: [], started: 0, cancelled: [] };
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

  const focusSnapshot = () => {
    const focus = state.focus;
    const status = !focus ? "idle" : focus.runningSince ? "running" : focus.startedAt ? "paused" : "waiting";
    return {
      state: focus ?? { phase: "idle", description: "", elapsedBefore: 0, targetSeconds: 0, cycleCount: 0, restNudges: 0 },
      prefs: { ...state.focusPrefs },
      status,
      elapsedSeconds: focus ? focus.elapsedBefore : 0,
      remainingSeconds: focus && focus.targetSeconds ? focus.targetSeconds - focus.elapsedBefore : null
    };
  };
  const localApiStatus = () => {
    const { config } = state.localApi;
    const baseUrl = `http://127.0.0.1:${config.port}`;
    return { ...config, running: config.enabled, error: null, baseUrl, mcpUrl: `${baseUrl}/mcp`, hasToken: true };
  };

  const reviewStatus = () => ({
    prefs: { ...state.review.prefs },
    state: { ...state.review.state },
    todayIsWorkday: state.review.todayIsWorkday,
    today: now().slice(0, 10)
  });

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
        project: normalizeProject(payload.project),
        reminderOffsets: payload.reminderOffsets?.length >= 2 ? payload.reminderOffsets : null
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
      // v3.2.0：多次提醒的提醒点（省略保留、null 清除）。
      if (patch.reminderOffsets !== undefined) {
        item.reminderOffsets = patch.reminderOffsets?.length >= 2 ? patch.reminderOffsets : null;
      }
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
    set_task_priority: ({ id, priority }) => {
      const item = findTask(id);
      const value = Math.min(3, Math.max(0, priority));
      if (!item || (item.priority ?? 0) === value) return false;
      item.priority = value;
      return true;
    },
    set_task_urgent: ({ id, urgent }) => {
      const item = findTask(id);
      if (!item || Boolean(item.urgent) === urgent) return false;
      item.urgent = urgent;
      return true;
    },
    // 转为记事便签（v3.2.5）。
    set_task_note: ({ id, isNote }) => {
      const item = findTask(id);
      if (!item || Boolean(item.isNote) === isNote) return false;
      item.isNote = isNote;
      touch(item);
      return true;
    },
    update_sticky_note_due: ({ payload }) => {
      const item = findTask(payload.taskId);
      if (item) {
        item.dueAt = payload.dueAt;
        touch(item);
      }
    },
    // 网络代理（v3.2.5）。
    get_network_status: () => ({ ...state.network }),
    set_network_proxy_mode: ({ mode }) => {
      state.network.proxyMode = mode;
      state.network.effectiveProxy = mode === "none" ? null : "http://127.0.0.1:7890";
      return { ...state.network };
    },
    // 四象限拖动（v3.2.2）。
    set_task_quadrant: ({ id, priority, urgent }) => {
      const item = findTask(id);
      if (!item || ((item.priority ?? 0) === priority && Boolean(item.urgent) === urgent)) return false;
      item.priority = priority;
      item.urgent = urgent;
      touch(item);
      return true;
    },
    // 专注计时（v3.2.2）：只模拟开始、暂停、停止的状态，不真的倒计时。
    get_focus_state: () => focusSnapshot(),
    focus_start: ({ payload }) => {
      const linked = payload.taskId ? findTask(payload.taskId) : null;
      const pomodoro = payload.mode === "pomodoro";
      state.focus = {
        phase: pomodoro ? "focus" : "stopwatch",
        taskId: payload.taskId ?? null,
        description: linked ? linked.description : payload.description ?? "",
        startedAt: now(),
        runningSince: now(),
        elapsedBefore: 0,
        targetSeconds: pomodoro ? state.focusPrefs.focusMinutes * 60 : 0,
        cycleCount: 0,
        restNudges: 0,
        heartbeat: now()
      };
      return focusSnapshot();
    },
    focus_pause: () => {
      if (state.focus) state.focus.runningSince = null;
      return focusSnapshot();
    },
    focus_resume: () => {
      if (state.focus) state.focus.runningSince = now();
      return focusSnapshot();
    },
    focus_skip_break: () => focusSnapshot(),
    focus_stop: () => {
      state.focus = null;
      return focusSnapshot();
    },
    save_focus_prefs: ({ prefs }) => {
      state.focusPrefs = { ...prefs };
      return focusSnapshot();
    },
    list_time_sessions: () => state.timeSessions.filter(item => !item.deletedAt),
    delete_time_session: ({ id }) => {
      const item = state.timeSessions.find(entry => entry.id === id);
      if (!item || item.deletedAt) return false;
      item.deletedAt = now();
      return true;
    },
    get_local_api_status: () => localApiStatus(),
    save_local_api_config: ({ config }) => {
      state.localApi.config = { ...config };
      const status = localApiStatus();
      emit("local-api-status", status);
      return status;
    },
    reveal_local_api_token: () => state.localApi.token,
    regenerate_local_api_token: () => {
      state.localApi.token = `trk_regenerated${state.localApi.calls.length}`;
      return state.localApi.token;
    },
    list_local_api_calls: () => state.localApi.calls,
    get_review_status: () => reviewStatus(),
    save_review_prefs: ({ prefs }) => {
      state.review.prefs = { ...prefs };
      return reviewStatus();
    },
    mark_review_shown: ({ scope, key }) => {
      const field = scope === "week" ? "weekly" : "daily";
      if (key > state.review.state[field]) state.review.state[field] = key;
      return reviewStatus();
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
    // v3.2.0：按草稿预览接下来几次（农历八月十五 20:00 的真实日期）。
    preview_recurring_rule: ({ count }) =>
      ["2027-09-15T20:00:00", "2028-10-03T20:00:00", "2029-09-22T20:00:00"].slice(0, count ?? 3),
    // v3.2.22：下一次提前提醒（避开非工作日时往前挪）。
    preview_recurring_advance: ({ payload }) => {
      const days = payload?.repeatOptions?.advanceDays;
      if (!days) return null;
      return payload.repeatOptions.advanceWorkday ? "2027-09-10T20:00:00" : `2027-09-${String(15 - days).padStart(2, "0")}T20:00:00`;
    },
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
    update_sticky_note_title: ({ payload }) => {
      const item = findTask(payload.taskId);
      if (item) {
        item.description = payload.title.trim() || "便签";
        touch(item);
      }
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
    set_todo_sticky_family: ({ visible }) => {
      state.todoSticky.hideFamily = !visible;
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
      merge: state.cloud.merge ?? null,
      authLostReason: state.cloud.authLostReason ?? ""
    }),
    cloud_test_connection: () => ({
      status: "ok",
      version: "3.2.31",
      schemaVersion: "3.0.0",
      syncFeatures: ["task.reminderOffsets", "recurring.repeatOptions", "time.sessions", "task.note"],
      authFeatures: ["auth.qr"]
    }),
    cloud_set_server_url: ({ serverUrl }) => {
      state.settings.cloudServerUrl = serverUrl || "";
      state.cloud.serverUrl = (serverUrl || "").trim() || state.cloud.defaultServerUrl;
      return commands.get_cloud_status();
    },
    cloud_qr_login_start: () => {
      qr.started += 1;
      return {
        sessionId: `qr-${qr.started}`,
        qrContent: `taskreminder://qr-login?v=1&code=MockCode${String(qr.started).padStart(24, "0")}`,
        expiresAt: new Date(Date.now() + 120000).toISOString(),
        expiresInSeconds: 120
      };
    },
    cloud_qr_login_poll: async ({ sessionId, knownStatus }) => {
      if (sessionId !== `qr-${qr.started}`) return { status: "expired" };
      const next = qr.queue.shift();
      if (!next) {
        await new Promise(resolve => setTimeout(resolve, 200));
        return { status: knownStatus ?? "pending", expiresAt: new Date(Date.now() + 100000).toISOString() };
      }
      if (next.status === "confirmed") {
        const cloud = commands.cloud_login({ payload: { username: next.username ?? "admin" } });
        return { status: "confirmed", scannerName: next.scannerName ?? null, cloud };
      }
      return { expiresAt: new Date(Date.now() + 60000).toISOString(), ...next };
    },
    cloud_qr_login_cancel: ({ sessionId }) => {
      qr.cancelled.push(sessionId);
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
    cloud_reconnect: () => {
      state.cloud.state = "connected";
      state.cloud.lastSyncTime = now();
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
    get_holiday_years: () => [2025, 2026, 2027],
    get_workday_flags: ({ start, days }) => {
      const [y, m, d] = start.split("-").map(Number);
      let out = "";
      for (let i = 0; i < days; i += 1) {
        const day = new Date(Date.UTC(y, m - 1, d + i)).getUTCDay();
        out += day === 0 || day === 6 ? "0" : "1";
      }
      return out;
    },
    workbench_catalog: () => {
      const cloud = state.cloud.mode === "cloud";
      return { source: cloud ? "server" : "builtin", prefsSupported: cloud, catalog: structuredClone(workbench.catalog) };
    },
    workbench_get_prefs: () => ({
      favorites: workbench.favorites ?? workbench.catalog.apps.filter(app => app.featured).map(app => app.key),
      updatedAt: workbench.updatedAt
    }),
    workbench_save_prefs: ({ favorites }) => {
      workbench.favorites = [...favorites];
      workbench.updatedAt = new Date().toISOString();
      return { favorites: workbench.favorites, updatedAt: workbench.updatedAt };
    },
    family_status: () => family.status(),
    family_state: () => family.state(),
    family_occurrences: ({ from, to }) => family.occurrences(from, to),
    family_api: args => family.api(args),
    family_refresh: () => emit("family-changed", null),
    family_sticky_todos: () => family.notes.todos(),
    list_family_stickies: () => family.notes.list(),
    get_family_sticky: args => family.notes.get(args),
    open_family_sticky: args => family.notes.open(args),
    close_family_sticky: args => family.notes.close(args),
    set_family_sticky_pinned: args => family.notes.pin(args),
    set_family_sticky_color: args => family.notes.color(args),
    show_main_window: () => null,
    hide_window: () => null,
    family_set_muted: ({ spaceId, muted }) => family.setMuted(spaceId, muted),
    reading_status: () => reading.status(),
    reading_api: args => reading.api(args),
    reading_upload_cover: () => ({ sha256: "b".repeat(64), size: 2048, mime: "image/webp", deduplicated: false }),
    reading_cover: () => new ArrayBuffer(0),
    inventory_status: () => inventory.status(),
    inventory_api: args => inventory.api(args),
    inventory_upload_photo: () => ({ sha256: "a".repeat(64), size: 1024, mime: "image/webp", deduplicated: false }),
    inventory_photo: () => Uint8Array.from(atob(window.__TAURI_MOCK__.inventoryPhoto ?? ""), char => char.charCodeAt(0)).buffer,
    inventory_read_image: () => new ArrayBuffer(0),
    inventory_copy_photo: () => null,
    inventory_save_photo: ({ name }) => `C:/Users/test/${name}.webp`,
    inventory_cache_load: ({ key }) => inventory.db.cache?.[key] ?? null,
    inventory_cache_save: ({ key, json }) => {
      inventory.db.cache = { ...(inventory.db.cache ?? {}), [key]: json };
    },
    inventory_cache_remove: () => null,
    inventory_create_todo: ({ itemId, kind, date, title }) => {
      const taskId = `todo-${itemId}-${kind}-${date}`;
      const created = !inventory.db.todos.includes(taskId);
      if (created) inventory.db.todos.push(taskId);
      return { taskId, created, dueAt: `${date} 17:30:00`, title };
    },
    // 待办状态（v3.2.26）：`inventory.db.doneTodos` 里的视为已完成。
    inventory_todo_states: ({ entries }) =>
      entries.map(({ itemId, kind, date }) => {
        const taskId = `todo-${itemId}-${kind}-${date}`;
        if (inventory.db.doneTodos?.includes(taskId)) return "done";
        return inventory.db.todos.includes(taskId) ? "active" : "none";
      }),
    inventory_save_text: () => "C:/Users/test/我家-物品清单.csv",
    check_holiday_updates: () => ({ changed: false, years: [2025, 2026, 2027] }),
    "plugin:dialog|message": ({ buttons }) => (buttons ? (seed.confirmAnswer ?? "Ok") : null),
    preview_notification_popup: () => null,
    end_notification_preview: () => null,
    is_notification_previewing: () => Boolean(seed.notificationPreviewing),
    get_notification_queue: () => state.notificationQueue,
    ack_notification: ({ payload }) => {
      state.notificationQueue = state.notificationQueue.filter(item => item.recordId !== payload.recordId);
      return state.notificationQueue;
    },
    complete_family_notification: ({ recordId }) => {
      const item = state.notificationQueue.find(entry => entry.recordId === recordId);
      if (family.db.offline) throw new Error("连不上服务器，联网后再点“完成”");
      if (item) {
        const { spaceId, entryId, occurrence } = item.family;
        family.api({ method: "POST", path: `family/spaces/${spaceId}/entries/${entryId}/complete`, body: { occurrence, done: true } });
      }
      state.notificationQueue = state.notificationQueue.filter(entry => entry.recordId !== recordId);
      return state.notificationQueue;
    },
    preview_attention: () => null,
    is_dev_mode: () => false,
    get_ui_state: () => null,
    emit_ui_state_changed: () => null,
    apply_quick_add_shortcut: () => null,
    list_backups: () => ({ backups: [], dir: "" }),
    create_backup_now: () => null,
    open_backup_dir: () => null,
    "plugin:app|version": () => "3.2.31",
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
    check_for_updates: ({ downloadIfAvailable }) => setUpdaterStatus({
      phase: state.latestRelease ? (state.updater.platformSupported && (downloadIfAvailable || state.settings.autoUpdateEnabled)
        ? "downloading" : "available") : "idle",
      release: state.latestRelease, lastCheckAt: now(), downloadedBytes: 0, error: null
    }),
    download_update: () => setUpdaterStatus({ phase: "downloading", downloadedBytes: 0, error: null }),
    cancel_update_download: () => setUpdaterStatus({ phase: "available", downloadedBytes: 0 }),
    install_ready_update: () => setUpdaterStatus({ phase: "installing" }),
    acknowledge_updater_quit: () => null,
    admin_list_releases: () => state.releases,
    admin_pick_release_file: () => ({
      path: "/mock/任务提醒_3.2.5_x64_zh-CN.msi",
      fileName: "任务提醒_3.2.31_x64_zh-CN.msi", fileSize: 2048, guessedVersion: "3.2.31"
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
    chat_check_availability: () => ({ enabled: chat.enabled, features: chat.features, fileLimits: chat.fileLimits }),
    chat_send_typing: () => null,
    open_standalone: () => null,
    standalone_pinned: () => Boolean(state.standalonePinned),
    set_standalone_pinned: ({ pinned }) => {
      state.standalonePinned = pinned;
      return pinned;
    },
    main_window_pong: () => null,
    chat_preview_image: () => Uint8Array.from(atob(PNG_BASE64), char => char.charCodeAt(0)).buffer,
    chat_pick_files: () => chat.pickFiles,
    chat_inspect_files: ({ paths }) => paths.map(path => ({ path, name: path.split(/[\\/]/).pop(), size: 2048 })),
    chat_upload_path: async ({ path, uploadId }) => {
      if (chat.uploadDelay) {
        emit("chat-upload-progress", [uploadId, 45, 100]);
        await new Promise(resolve => setTimeout(resolve, chat.uploadDelay));
      }
      const picked = chat.pickFiles.find(item => item.path === path);
      return uploadChatFile(path.split(/[\\/]/).pop(), picked?.size ?? 2048);
    },
    chat_upload_bytes: bytes => uploadChatFile("截图.png", bytes?.length ?? 100),
    chat_file_bytes: ({ thumbnail }) => Uint8Array.from(atob((thumbnail ? chat.thumbnail : chat.png) ?? PNG_BASE64), char => char.charCodeAt(0)).buffer,
    // v3.2.26：`chat.holdDownloads` 为真时停在下载中，由测试用 `chat.downloads[…]` 推进、完成或报错。
    chat_save_file: ({ name, downloadId }) => heldDownload(downloadId, `C:/Users/me/Downloads/${name}`),
    chat_cancel_download: ({ downloadId }) => {
      const held = chat.downloads.find(item => item.id === downloadId);
      held?.finish(null);
      return Boolean(held);
    },
    chat_copy_image: () => null,
    chat_reveal_file: () => null,
    // v3.2.18：打开文件夹、定位消息、微盘。
    chat_open_folder: ({ name, downloadId }) => heldDownload(downloadId, `C:/Users/me/Downloads/任务提醒/${name}`),
    chat_locate_message: () => null,
    drive_status: () => ({
      cloud: state.cloud.mode === "cloud", userId: state.cloud.userId ?? "", online: !drive.offline, supported: drive.supported, fileLimits: chat.fileLimits,
      shareSupported: drive.supported && drive.shareSupported, serverUrl: "http://127.0.0.1:8080"
    }),
    drive_api: ({ method, path, body }) => driveApi(method, path, body),
    // 头像（v3.2.16）。`chat_set_avatar` 的请求体是原始字节，群聊 ID 在请求头里。
    chat_my_avatar: () => ({ avatar: chat.myAvatar ?? null }),
    chat_set_avatar: (_bytes, options) => saveMockAvatar(options?.headers?.["x-conversation-id"] ?? null, "e".repeat(64)),
    chat_remove_avatar: ({ conversationId }) => saveMockAvatar(conversationId, null),
    chat_avatar_bytes: () => Uint8Array.from(atob(PNG_BASE64), char => char.charCodeAt(0)).buffer,
    // 截图（v3.2.16）。画面由 `__TAURI_MOCK__.shot` 给出（RGBA），缺省是一张渐变图。
    screenshot_supported: () => chat.screenshotSupported ?? true,
    screenshot_start: () => null,
    screenshot_frame: () => mockShotFrame(),
    screenshot_ready: () => null,
    screenshot_log: () => null,
    screenshot_failed: () => null,
    screenshot_cancel: () => null,
    screenshot_finish: png => {
      chat.lastShot = png;
      return null;
    },
    screenshot_save: () => "C:/Users/me/Pictures/截图.png",
    screenshot_take: () => Uint8Array.from(atob(PNG_BASE64), char => char.charCodeAt(0)).buffer,
    screenshot_scroll_start: () => null,
    screenshot_scroll_auto: () => null,
    // 4 × 2 的预览：前 8 字节为小端的宽与高。
    screenshot_scroll_preview: () => {
      const bytes = new Uint8Array(8 + 4 * 2 * 4).fill(255);
      bytes.set([4, 0, 0, 0, 2, 0, 0, 0]);
      return bytes.buffer;
    },
    screenshot_scroll_finish: () => null,
    // 置顶、收藏、语音通话（v3.2.17）。
    chat_list_pins: ({ conversationId }) =>
      chat.pins
        .filter(item => item.conversationId === conversationId)
        .map(item => ({
          message: chat.messages.find(entry => entry.id === item.messageId),
          pinnedBy: item.pinnedBy, pinnedByName: item.pinnedByName, pinnedAt: item.pinnedAt,
          canUnpin: item.pinnedBy === state.cloud.userId
        })),
    chat_set_pin: ({ conversationId, messageId, pinned }) => {
      chat.pins = chat.pins.filter(item => item.messageId !== messageId);
      if (pinned) {
        chat.pins.unshift({
          conversationId, messageId, pinnedBy: state.cloud.userId, pinnedByName: myChatName(), pinnedAt: new Date().toISOString()
        });
      }
      return null;
    },
    chat_list_favorites: ({ query }) => {
      const matched = chat.favorites.filter(
        item =>
          (!query.keyword || `${item.content} ${item.senderName} ${item.conversationName}`.includes(query.keyword)) &&
          (!query.kind || item.msgType === query.kind) &&
          (!query.beforeId || item.id < query.beforeId)
      );
      return { items: matched.slice(0, query.limit ?? 30), hasMore: matched.length > (query.limit ?? 30) };
    },
    chat_add_favorite: ({ payload }) => {
      const known = chat.favorites.find(item => item.messageId === payload.messageId);
      if (known) return known;
      const source = chat.messages.find(item => item.id === payload.messageId);
      const conversation = findChat(payload.conversationId);
      const created = {
        id: nextMessageId++, messageId: source.id, conversationId: conversation.id, conversationKind: conversation.kind,
        conversationName: conversation.name, senderId: source.senderId, senderName: source.senderName, msgType: source.msgType,
        content: source.content, attachment: source.attachment ?? null, messageAt: source.createdAt, favoritedAt: new Date().toISOString()
      };
      chat.favorites.unshift(created);
      return created;
    },
    chat_remove_favorite: ({ favoriteId }) => {
      chat.favorites = chat.favorites.filter(item => item.id !== favoriteId);
      return null;
    },
    call_supported: () => chat.callSupported ?? true,
    call_start: () => null,
    call_ready: () => [],
    call_dial: () => mockCallSession(),
    call_accept: () => mockCallSession(),
    // 测试经 `window.__callSignal` 把信令转给另一个页面。
    call_signal: ({ payload }) => window.__callSignal?.(payload.kind, payload.data) ?? null,
    call_ping: () => true,
    call_hang_up: () => null,
    call_close: () => null,
    chat_list_contacts: () => chat.contacts,
    chat_list_conversations: () => chat.conversations.map(chatSummary),
    chat_get_conversation: ({ conversationId }) => chatDetail(conversationId),
    chat_open_direct: ({ payload }) => {
      const peer = chat.contacts.find(item => item.id === payload.peerUserId);
      const existing = chat.conversations.find(item => item.peer?.id === payload.peerUserId);
      return chatSummary(existing ?? addConversation("direct", peer.nickname, { peer }));
    },
    chat_create_group: ({ payload }) => {
      const created = addConversation("group", payload.name, {
        ownerId: state.cloud.userId, myRole: "owner", memberCount: payload.memberIds.length + 1
      });
      chat.members[created.id] = [chatMember(state.cloud.userId, "owner"), ...payload.memberIds.map(id => chatMember(id, "member"))];
      return chatSummary(created);
    },
    chat_update_conversation: ({ conversationId, payload }) => {
      const item = findChat(conversationId);
      if (payload.name !== undefined) item.name = payload.name;
      if (payload.muted !== undefined) item.muted = payload.muted;
      if (payload.pinned !== undefined) item.pinnedAt = payload.pinned ? new Date().toISOString() : null;
      return chatSummary(item);
    },
    chat_add_members: ({ conversationId, payload }) => {
      const members = (chat.members[conversationId] ??= []);
      members.push(...payload.userIds.map(id => chatMember(id, "member")));
      findChat(conversationId).memberCount = members.length;
      return chatDetail(conversationId);
    },
    chat_remove_member: ({ conversationId, userId }) => {
      chat.members[conversationId] = (chat.members[conversationId] ?? []).filter(item => item.userId !== userId);
      if (userId === state.cloud.userId) chat.conversations = chat.conversations.filter(item => item.id !== conversationId);
      else findChat(conversationId).memberCount = chat.members[conversationId].length;
    },
    chat_dissolve_group: ({ conversationId }) => {
      chat.conversations = chat.conversations.filter(item => item.id !== conversationId);
    },
    chat_list_messages: ({ conversationId, beforeId, afterId, aroundId, limit = 50 }) => {
      let messages = chatMessagesOf(conversationId);
      if (aroundId !== undefined) {
        const olderLimit = limit - Math.floor(limit / 2);
        const older = messages.filter(item => item.id <= aroundId);
        const newer = messages.filter(item => item.id > aroundId);
        return {
          messages: [...older.slice(-olderLimit), ...newer.slice(0, Math.floor(limit / 2))],
          hasMore: older.length > olderLimit,
          hasNewer: newer.length > Math.floor(limit / 2)
        };
      }
      if (afterId !== undefined) {
        messages = messages.filter(item => item.id > afterId);
        return { messages: messages.slice(0, limit), hasMore: messages.length > limit };
      }
      if (beforeId !== undefined) messages = messages.filter(item => item.id < beforeId);
      return { messages: messages.slice(-limit), hasMore: messages.length > limit };
    },
    chat_send_message: ({ conversationId, payload }) => {
      if (chat.failSends > 0) {
        chat.failSends -= 1;
        throw "网络请求失败";
      }
      const quoted = chat.messages.find(item => item.id === payload.replyToId);
      const created = chatMessage(nextMessageId++, conversationId, state.cloud.userId, myChatName(), payload.content, {
        clientMsgId: payload.clientMsgId,
        replyToId: payload.replyToId ?? null,
        replyTo: quoted
          ? { id: quoted.id, senderId: quoted.senderId, senderName: quoted.senderName, content: quoted.content, recalled: false }
          : null,
        createdAt: minutesAgo(0),
        ...(payload.fileId
          ? {
              msgType: payload.msgType,
              attachment: { ...chat.files[payload.fileId], name: payload.content, available: true }
            }
          : {})
      });
      chat.messages.push(created);
      return created;
    },
    chat_recall_message: ({ conversationId, messageId }) => {
      const item = chatMessagesOf(conversationId).find(entry => entry.id === messageId);
      Object.assign(item, { content: "", recalledAt: minutesAgo(0), recalledBy: state.cloud.userId });
      return item;
    },
    chat_mark_read: ({ conversationId, payload }) => {
      Object.assign(findChat(conversationId), { lastReadMsgId: payload.lastReadMsgId, unreadCount: 0 });
      return { conversationId, lastReadMsgId: payload.lastReadMsgId, unreadCount: 0 };
    },
    chat_search_messages: ({ conversationId, keyword, beforeId, limit = 20 }) => {
      const terms = keyword.toLowerCase().split(/\s+/).filter(Boolean);
      const matched = chatMessagesOf(conversationId)
        .filter(item => !item.recalledAt && item.msgType === "text")
        .filter(item => terms.every(term => item.content.toLowerCase().includes(term)))
        .filter(item => beforeId === undefined || item.id < beforeId)
        .reverse();
      return { messages: matched.slice(0, limit), hasMore: matched.length > limit };
    },
    chat_hide_messages: ({ conversationId, payload }) => {
      const ids = chatMessagesOf(conversationId).map(item => item.id).filter(id => payload.messageIds.includes(id));
      chat.hidden.push(...ids);
      return { conversationId, messageIds: ids };
    },
    chat_clear_conversation: ({ conversationId }) => {
      const messages = chatMessagesOf(conversationId);
      const clearedBeforeId = messages[messages.length - 1]?.id ?? 0;
      chat.hidden.push(...messages.map(item => item.id));
      Object.assign(findChat(conversationId), { unreadCount: 0, lastReadMsgId: clearedBeforeId });
      return { conversationId, clearedBeforeId };
    },
    chat_alert_snapshot: () => chat.digest,
    chat_alert_open: () => null,
    chat_alert_dismiss: () => null,
    chat_alert_mark_seen: () => null,
    chat_get_preferences: () => chat.preferences,
    chat_set_preferences: ({ preferences }) => {
      chat.preferences = preferences;
    },
    chat_set_active_conversation: () => null,
    chat_open_link: () => null,
    "plugin:window|is_fullscreen": () => Boolean(window.__TAURI_MOCK_FULLSCREEN__),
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
    "set_task_priority",
    "set_task_note",
    "update_sticky_note_due",
    "set_task_quadrant",
    "delete_time_session",
    "set_sticky_note_color",
    "update_sticky_note_title",
    "create_recurring_task",
    "update_recurring_task",
    "preview_recurring_rule",
    "preview_recurring_advance",
    "pause_recurring_task",
    "resume_recurring_task",
    "delete_recurring_task",
    "set_recurring_temp_reminder",
    "save_settings"
  ]);

  const failures = { ...(seed.failures ?? {}) };
  window.__TAURI_MOCK__ = { failures, state, calls, emit, setUpdaterStatus, chat, qr, workbench, inventory, reading, drive, family };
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
    async invoke(cmd, args = {}, options) {
      const raw = args instanceof Uint8Array;
      calls.push({ cmd, args: raw ? { bytes: args.length, headers: options?.headers ?? null } : JSON.parse(JSON.stringify(args ?? {})) });
      // 模拟后端报错：`failures: { 命令名: 错误文字 }`。
      if (failures[cmd]) throw failures[cmd];
      const handler = commands[cmd];
      if (!handler) {
        // 窗口、托盘等其他插件命令在浏览器中没有意义，返回空值。
        return null;
      }
      const result = await handler(args, options);
      if (MUTATIONS.has(cmd)) dataChanged();
      // 原始字节（如聊天图片）按原样返回。
      if (result instanceof ArrayBuffer) return result;
      return result === undefined ? null : JSON.parse(JSON.stringify(result));
    }
  };
  // 与 tauri-plugin-dialog 的初始化脚本一致：alert / confirm 都是异步命令，confirm 返回 Promise。
  window.alert = message => void window.__TAURI_INTERNALS__.invoke("plugin:dialog|message", { message: String(message) });
  window.confirm = async message =>
    "Ok" === (await window.__TAURI_INTERNALS__.invoke("plugin:dialog|message", { message: String(message), buttons: "OkCancel" }));
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener(event, eventId) {
      commands["plugin:event|unlisten"]({ event, eventId });
    }
  };
})();
