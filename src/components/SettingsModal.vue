<template>
  <Modal
    :open="settingsOpen"
    title="应用设置"
    size="wide"
    :busy="saving"
    :error="saveError"
    @close="settingsOpen = false"
    @confirm="saveSettings"
  >
    <div class="settings-layout">
      <nav class="settings-nav" role="tablist" aria-label="设置分类">
        <button
          v-for="item in SETTINGS_TABS"
          :key="item.key"
          type="button"
          role="tab"
          class="settings-nav-item"
          :class="{ active: settingsTab === item.key }"
          :aria-selected="settingsTab === item.key"
          @click="settingsTab = item.key"
        >
          {{ item.label }}
        </button>
      </nav>
      <div class="settings-panel">
        <div v-show="settingsTab === 'cloud'" class="settings-pane" role="tabpanel">
          <!-- 运行模式与云端服务（v3.0.0） -->
          <div class="modal-section">
            <div class="cloud-section-header">
              <span class="cell-title">运行模式</span>
              <span class="field-hint">随时可在本地与云端模式间安全切换与双向合并</span>
            </div>
            <div class="mode-selector-grid">
              <button
                type="button"
                class="mode-card"
                :class="{ active: !isCloudMode }"
                :disabled="modeSwitching || cloudMerging"
                @click="handleSelectMode('local')"
              >
                <div class="mode-card-title">本地模式</div>
                <div class="mode-card-desc">数据仅保存在当前设备，无需登录，随时离线使用。</div>
              </button>
              <button
                type="button"
                class="mode-card"
                :class="{ active: isCloudMode }"
                :disabled="modeSwitching || cloudMerging"
                @click="handleSelectMode('cloud')"
              >
                <div class="mode-card-title">云端模式</div>
                <div class="mode-card-desc">登录账号后数据存储在云端服务，支持多设备实时同步。</div>
              </button>
            </div>
            <p v-if="cloudMerging" class="field-hint" role="status">
              本地数据正在后台合并到云端（{{ formatMergeProgress(cloudStatus?.merge) }}），完成前暂不能切换模式或退出登录。
            </p>

            <!-- 云端账号信息条 -->
            <div class="cloud-account-box">
              <template v-if="cloudStatus?.loggedIn">
                <div class="cloud-account-meta">
                  <div class="cloud-account-name">
                    <strong>{{ cloudStatus.nickname || cloudStatus.username }}</strong>
                    <span class="cell-muted">(@{{ cloudStatus.username }})</span>
                    <span class="chip" :class="cloudStatus.role === 'admin' ? 'is-recurring' : 'is-task'">
                      {{ cloudStatus.role === "admin" ? "管理员" : "普通用户" }}
                    </span>
                  </div>
                  <div class="field-hint">
                    状态：{{ syncStateLabel(cloudStatus.state) }}
                    <span v-if="cloudStatus.pendingCount > 0"> · {{ cloudStatus.pendingCount }} 条待同步</span>
                    <span v-if="cloudStatus.lastSyncTime"> · 最近同步 {{ formatDateTime(cloudStatus.lastSyncTime) }}</span>
                  </div>
                </div>
                <div class="cloud-account-actions">
                  <button
                    v-if="isCloudMode"
                    type="button"
                    class="button secondary compact-btn"
                    :disabled="syncIndicator"
                    @click="cloudStatus.state === 'offline' ? handleReconnect() : handleManualSync()"
                  >
                    {{ syncIndicator ? "同步中..." : cloudStatus.state === "offline" ? "立即重连" : "立即同步" }}
                  </button>
                  <button type="button" class="button secondary compact-btn" @click="openProfileModal">
                    资料与改密
                  </button>
                  <button
                    v-if="isAdmin"
                    type="button"
                    class="button secondary compact-btn"
                    @click="openAdminUsers"
                  >
                    账号管理
                  </button>
                  <button v-if="isAdmin" type="button" class="button secondary compact-btn" @click="adminReleasesOpen = true">
                    更新包管理
                  </button>
                  <button type="button" class="button danger compact-btn" :disabled="cloudMerging" @click="handleLogout">
                    退出登录
                  </button>
                </div>
              </template>
              <template v-else>
                <div class="cloud-account-meta">
                  <div class="cell-title">尚未登录云端账号</div>
                  <div class="field-hint">登录后可一键切换至云端模式，或在多台设备间同步待办与便签。</div>
                </div>
                <button type="button" class="button compact-btn" @click="openLoginModal(false)">
                  登录云端账号
                </button>
              </template>
            </div>

            <!-- 服务端地址配置 -->
            <div class="form-row compact" style="margin-top: 8px;">
              <label>云端服务地址</label>
              <input
                class="input"
                v-model="serverUrlInput"
                :placeholder="defaultServerUrl"
                style="flex: 1"
              />
              <button type="button" class="button secondary" :disabled="serverTesting" @click="handleTestServerUrl">
                {{ serverTesting ? "测试中..." : "测试连接" }}
              </button>
              <button type="button" class="button secondary" :disabled="serverSaving" @click="handleSaveServerUrl">
                应用地址
              </button>
              <button
                v-if="serverUrlInput"
                type="button"
                class="button secondary"
                @click="handleRestoreDefaultServer"
              >
                恢复默认
              </button>
            </div>
            <div v-if="insecureServerWarning" class="cloud-banner is-warning" style="margin-top: 6px;">
              当前填写的是非加密 HTTP 公网地址，账号与业务数据将以明文传输，建议配置 HTTPS。
            </div>
            <div v-if="serverHint" class="form-row compact" style="margin-top: 4px;">
              <span class="field-hint" :class="{ 'is-error': serverHintError }">{{ serverHint }}</span>
            </div>
            <!-- 网络代理（v3.2.5） -->
            <div class="form-row compact" style="margin-top: 8px;">
              <label>网络代理</label>
              <select
                class="select"
                :value="networkStatus?.proxyMode ?? 'none'"
                :disabled="proxySaving"
                @change="handleProxyModeChange(($event.target as HTMLSelectElement).value as ProxyMode)"
              >
                <option value="none">不使用代理（直连）</option>
                <option value="system">跟随系统代理</option>
              </select>
              <span class="field-hint">{{ proxyHint }}</span>
            </div>
          </div>
        </div>
        <div v-show="settingsTab === 'general'" class="settings-pane" role="tabpanel">
          <div class="modal-section">
            <div class="form-row compact">
              <label>
                <input type="checkbox" v-model="settingsDraft.autoStartEnabled" /> 开机自启
              </label>
            </div>
            <div class="form-row compact">
              <label>
                <input type="checkbox" v-model="settingsDraft.holidayAutoUpdate" /> 自动更新节假日数据
              </label>
              <button class="button secondary" type="button" :disabled="holidayChecking" @click="handleCheckHolidays">
                {{ holidayChecking ? "检查中…" : "立即检查" }}
              </button>
              <span class="field-hint" :class="{ 'is-error': holidayCheckError }">{{ holidayHint }}</span>
            </div>
            <div class="form-row compact">
              <label>
                <input type="checkbox" v-model="settingsDraft.stickySnapEnabled" /> 便签贴边吸附
              </label>
              <span class="field-hint">{{ stickySnapHint }}</span>
            </div>
          </div>
        </div>
        <div v-show="settingsTab === 'reminder'" class="settings-pane" role="tabpanel">
          <div class="modal-section">
            <div class="form-row compact">
              <label>
                <input type="checkbox" v-model="settingsDraft.soundEnabled" /> 提示音
              </label>
              <button type="button" class="button secondary" title="播放提醒弹窗的提示音" @click="playChime">试听</button>
              <label title="全屏程序或游戏中也能看到提醒；勿扰时段内不发送">
                <input type="checkbox" v-model="settingsDraft.nativeNotificationEnabled" /> 同时发送系统通知
              </label>
            </div>
            <div class="form-row compact">
              <label>稍后提醒分钟数</label>
              <input class="input" type="number" min="1" v-model.number="settingsDraft.snoozeMinutes" />
            </div>
            <div class="form-row compact">
              <label>
                <input type="checkbox" v-model="settingsDraft.quietHoursEnabled" /> 勿扰时段
              </label>
              <DateTimeInput
                type="time"
                v-model="settingsDraft.quietHoursStart"
                label="勿扰开始时间"
                :disabled="!settingsDraft.quietHoursEnabled"
                style="width: 130px"
              />
              <span class="field-hint">至</span>
              <DateTimeInput
                type="time"
                v-model="settingsDraft.quietHoursEnd"
                label="勿扰结束时间"
                :disabled="!settingsDraft.quietHoursEnabled"
                style="width: 130px"
              />
            </div>
            <div v-if="settingsDraft.quietHoursEnabled" class="form-row compact">
              <span class="field-hint">{{ quietHoursHint }}</span>
            </div>
          </div>
          <div class="modal-section">
            <div v-if="isWindows" class="form-row compact">
              <label>全屏提醒效果</label>
              <select class="select" v-model="settingsDraft.attentionEffect" aria-label="全屏提醒效果">
                <option v-for="item in ATTENTION_EFFECT_OPTIONS" :key="item.value" :value="item.value">{{ item.label }}</option>
              </select>
              <label title="提醒弹窗（及全屏边缘柔光）持续停留，直到处理完提醒才消失">
                <input type="checkbox" v-model="settingsDraft.attentionUntilHandled" />
                持续到处理
              </label>
              <button
                type="button"
                class="button secondary"
                title="按当前选择在每块屏幕上播放一次"
                :disabled="settingsDraft.attentionEffect === 'off' || attentionPreviewing"
                @click="handlePreviewAttention"
              >
                预览
              </button>
            </div>
            <div v-if="isWindows" class="form-row compact">
              <span class="field-hint" :class="{ 'is-error': !!attentionPreviewError }">{{ attentionHint }}</span>
            </div>
            <div v-if="isWindows" class="form-row compact" title="越强光晕越宽、越向屏幕中间延伸，可点“预览”查看">
              <label for="attention-intensity">光晕强度</label>
              <input
                id="attention-intensity"
                class="settings-range"
                type="range"
                :min="ATTENTION_INTENSITY_MIN"
                :max="ATTENTION_INTENSITY_MAX"
                step="1"
                v-model.number="settingsDraft.attentionIntensity"
                :disabled="settingsDraft.attentionEffect === 'off'"
                style="flex: 1"
              />
              <span class="tag">{{ attentionIntensityLabel(settingsDraft.attentionIntensity) }}</span>
            </div>
            <div v-if="isWindows" class="form-row compact" title="错过的提醒仍用橙色标出">
              <label id="attention-color-label">光晕颜色</label>
              <div class="attention-swatches" role="radiogroup" aria-labelledby="attention-color-label">
                <button
                  v-for="item in ATTENTION_COLOR_PRESETS"
                  :key="item.value || 'default'"
                  type="button"
                  role="radio"
                  class="attention-swatch"
                  :class="{ active: attentionColor === item.value, 'is-default': !item.value }"
                  :style="item.value ? { background: item.value } : undefined"
                  :aria-checked="attentionColor === item.value"
                  :aria-label="item.label"
                  :title="item.label"
                  :disabled="settingsDraft.attentionEffect === 'off'"
                  @click="settingsDraft.attentionColor = item.value"
                ></button>
                <input
                  type="color"
                  class="attention-swatch is-custom"
                  :class="{ active: attentionColorCustom }"
                  :value="attentionColorPickerValue"
                  aria-label="自选光晕颜色"
                  title="自选颜色"
                  :disabled="settingsDraft.attentionEffect === 'off'"
                  @input="settingsDraft.attentionColor = normalizeAttentionColor(($event.target as HTMLInputElement).value)"
                />
              </div>
              <span class="tag">{{ attentionColorLabel(settingsDraft.attentionColor) }}</span>
            </div>
            <div class="form-row compact">
              <label>未处理时再次提醒</label>
              <select class="select" v-model.number="settingsDraft.attentionRepeatMinutes" aria-label="未处理时再次提醒">
                <option v-for="item in ATTENTION_REPEAT_OPTIONS" :key="item.value" :value="item.value">{{ item.label }}</option>
              </select>
              <select
                v-if="settingsDraft.attentionRepeatMinutes > 0"
                class="select"
                v-model.number="settingsDraft.attentionRepeatLimit"
                aria-label="最多再提醒"
              >
                <option v-for="item in ATTENTION_REPEAT_LIMIT_OPTIONS" :key="item.value" :value="item.value">{{ item.label }}</option>
              </select>
              <span class="field-hint">{{
                attentionRepeatHint(settingsDraft.attentionRepeatMinutes, settingsDraft.attentionEffect, settingsDraft.attentionRepeatLimit)
              }}</span>
            </div>
            <div class="form-row compact">
              <label>提醒弹窗位置</label>
              <select class="select" v-model="settingsDraft.notificationScreen" aria-label="提醒弹窗位置">
                <option v-for="item in NOTIFICATION_SCREEN_OPTIONS" :key="item.value" :value="item.value">{{ item.label }}</option>
              </select>
              <span class="field-hint">显示在该屏幕右下角，避开{{ taskbarLabel }}</span>
            </div>
            <!-- 弹窗大小（v3.2.19）：以默认大小为 100%，文字与按钮同比缩放。 -->
            <div class="form-row compact">
              <label for="notification-scale">提醒弹窗大小</label>
              <input
                id="notification-scale"
                class="settings-range"
                type="range"
                :min="NOTIFICATION_SCALE_MIN"
                :max="NOTIFICATION_SCALE_MAX"
                step="10"
                v-model.number="settingsDraft.notificationScale"
                style="flex: 1"
              />
              <span class="tag">{{ settingsDraft.notificationScale }}%</span>
              <button
                v-if="settingsDraft.notificationScale !== NOTIFICATION_SCALE_DEFAULT"
                type="button"
                class="button secondary"
                @click="settingsDraft.notificationScale = NOTIFICATION_SCALE_DEFAULT"
              >
                恢复默认
              </button>
              <button type="button" class="button secondary" title="按当前大小显示几秒示例弹窗" @click="handlePreviewPopup">预览弹窗</button>
            </div>
            <div v-if="popupPreviewError" class="form-row compact">
              <span class="field-hint is-error">{{ popupPreviewError }}</span>
            </div>
            <div class="form-row compact">
              <label>提醒弹窗主题</label>
              <select class="select" v-model="settingsDraft.notificationTheme">
                <option value="system">跟随系统</option>
                <option value="app">跟随应用</option>
                <option value="light">浅色</option>
                <option value="dark">深色</option>
              </select>
            </div>
          </div>
        </div>
        <div v-show="settingsTab === 'shortcuts'" class="settings-pane" role="tabpanel">
          <div class="modal-section">
            <div class="form-row compact">
              <label>
                <input type="checkbox" v-model="settingsDraft.quickAddEnabled" /> 快速添加快捷键
              </label>
              <input
                class="input shortcut-input"
                :class="{ 'is-recording': shortcutRecording === 'quickAdd' }"
                readonly
                :disabled="!settingsDraft.quickAddEnabled"
                :value="shortcutRecording === 'quickAdd' ? '请按下组合键…' : formatAccelerator(settingsDraft.quickAddShortcut)"
                title="点击后按下新的组合键，Esc 取消"
                @focus="shortcutRecording = 'quickAdd'"
                @blur="shortcutRecording = null"
                @keydown.prevent="handleShortcutKeydown($event, 'quickAdd')"
              />
            </div>
            <div class="form-row compact">
              <label>显示/隐藏全部便签</label>
              <input
                class="input shortcut-input"
                :class="{ 'is-recording': shortcutRecording === 'stickyToggle' }"
                readonly
                :value="
                  shortcutRecording === 'stickyToggle'
                    ? '请按下组合键…'
                    : settingsDraft.stickyToggleShortcut
                      ? formatAccelerator(settingsDraft.stickyToggleShortcut)
                      : '未设置'
                "
                title="点击后按下新的组合键，Esc 取消"
                @focus="shortcutRecording = 'stickyToggle'"
                @blur="shortcutRecording = null"
                @keydown.prevent="handleShortcutKeydown($event, 'stickyToggle')"
              />
              <button
                v-if="settingsDraft.stickyToggleShortcut"
                class="button secondary"
                type="button"
                @click="settingsDraft.stickyToggleShortcut = ''"
              >
                清除
              </button>
              <span class="field-hint">托盘菜单也可以显示或隐藏全部便签</span>
            </div>
            <div class="form-row compact">
              <label>显示/隐藏主窗口</label>
              <input
                class="input shortcut-input"
                :class="{ 'is-recording': shortcutRecording === 'mainWindow' }"
                readonly
                :value="
                  shortcutRecording === 'mainWindow'
                    ? '请按下组合键…'
                    : settingsDraft.mainWindowShortcut
                      ? formatAccelerator(settingsDraft.mainWindowShortcut)
                      : '未设置'
                "
                title="点击后按下新的组合键，Esc 取消"
                @focus="shortcutRecording = 'mainWindow'"
                @blur="shortcutRecording = null"
                @keydown.prevent="handleShortcutKeydown($event, 'mainWindow')"
              />
              <button
                v-if="settingsDraft.mainWindowShortcut"
                class="button secondary"
                type="button"
                @click="settingsDraft.mainWindowShortcut = ''"
              >
                清除
              </button>
              <span class="field-hint">在任何程序中按下唤醒主窗口；主窗口在最前面时按下隐藏到托盘</span>
            </div>
            <div class="form-row compact">
              <label>呼出聊天</label>
              <input
                class="input shortcut-input"
                :class="{ 'is-recording': shortcutRecording === 'chat' }"
                readonly
                :value="
                  shortcutRecording === 'chat'
                    ? '请按下组合键…'
                    : settingsDraft.chatShortcut
                      ? formatAccelerator(settingsDraft.chatShortcut)
                      : '未设置'
                "
                title="点击后按下新的组合键，Esc 取消"
                @focus="shortcutRecording = 'chat'"
                @blur="shortcutRecording = null"
                @keydown.prevent="handleShortcutKeydown($event, 'chat')"
              />
              <button
                v-if="settingsDraft.chatShortcut"
                class="button secondary"
                type="button"
                @click="settingsDraft.chatShortcut = ''"
              >
                清除
              </button>
              <span class="field-hint">打开聊天（有新消息时直接打开对应会话），已打开独立聊天窗口时呼出它；聊天在最前面时按下隐藏</span>
            </div>
            <div v-if="screenshotAvailable" class="form-row compact">
              <label>截图</label>
              <input
                class="input shortcut-input"
                :class="{ 'is-recording': shortcutRecording === 'screenshot' }"
                readonly
                :value="
                  shortcutRecording === 'screenshot'
                    ? '请按下组合键…'
                    : settingsDraft.screenshotShortcut
                      ? formatAccelerator(settingsDraft.screenshotShortcut)
                      : '未设置'
                "
                title="点击后按下新的组合键，Esc 取消"
                aria-label="截图快捷键"
                @focus="shortcutRecording = 'screenshot'"
                @blur="shortcutRecording = null"
                @keydown.prevent="handleShortcutKeydown($event, 'screenshot')"
              />
              <button
                v-if="settingsDraft.screenshotShortcut"
                class="button secondary"
                type="button"
                @click="settingsDraft.screenshotShortcut = ''"
              >
                清除
              </button>
              <span class="field-hint">在任何程序中截图并标注，完成后复制到剪贴板；正在聊天时同时放进输入框</span>
            </div>
            <div v-if="quickAddShortcutError" class="form-row compact">
              <span class="field-hint is-error">{{ quickAddShortcutError }}</span>
            </div>
          </div>
          <div class="modal-section">
            <div class="form-row compact shortcut-help-row">
              <label>主窗口快捷键</label>
              <dl class="shortcut-help">
                <template v-for="item in SHORTCUT_HELP" :key="item.keys">
                  <dt><kbd>{{ item.keys }}</kbd></dt>
                  <dd>{{ item.label }}</dd>
                </template>
              </dl>
            </div>
          </div>
        </div>
        <div v-show="settingsTab === 'appearance'" class="settings-pane" role="tabpanel">
          <div class="modal-section">
            <div class="form-row compact skin-row">
              <label>配色风格</label>
              <SkinPicker />
            </div>
            <div class="form-row compact">
              <label></label>
              <span class="field-hint">点选后立即生效，便签、提醒弹窗与聊天窗口一起变；深色与浅色仍用标题栏的按钮切换</span>
            </div>
            <div class="form-row compact">
              <label>界面缩放</label>
              <input class="settings-range" type="range" min="0.8" max="1.2" step="0.05" v-model.number="uiScale" style="flex: 1" />
              <span class="tag">{{ uiScalePercent }}%</span>
            </div>
            <div class="form-row compact">
              <label>主窗口透明度</label>
              <input class="settings-range" type="range" min="0.3" max="1" step="0.05" v-model.number="windowOpacity" aria-label="主窗口透明度" style="flex: 1" />
              <span class="tag">{{ windowOpacityPercent }}%</span>
            </div>
            <div class="form-row compact">
              <label>便签透明度</label>
              <input class="settings-range" type="range" min="0.3" max="1" step="0.05" v-model.number="stickyNoteOpacity" aria-label="便签透明度" style="flex: 1" />
              <span class="tag">{{ stickyNoteOpacityPercent }}%</span>
            </div>
            <div class="form-row compact">
              <label></label>
              <span class="field-hint">便签透明度用于桌面便签与便签集合，拖动时已打开的便签立即变化；取消设置会恢复原来的透明度</span>
            </div>
          </div>
        </div>
        <div v-show="settingsTab === 'data'" class="settings-pane" role="tabpanel">
          <div class="modal-section">
            <div class="form-row compact">
              <label>数据</label>
              <button class="button secondary" type="button" @click="openData">导入导出与备份…</button>
              <span class="field-hint">JSON 备份、Markdown、日历（ICS），每天自动备份</span>
            </div>
            <div class="form-row compact">
              <label>已完成待办保留</label>
              <select class="select" v-model.number="settingsDraft.completedRetentionDays">
                <option v-for="item in COMPLETED_RETENTION_OPTIONS" :key="item.value" :value="item.value">{{ item.label }}</option>
              </select>
              <span class="field-hint">{{ completedRetentionHint(settingsDraft.completedRetentionDays, isCloudMode) }}</span>
            </div>
            <div class="form-row compact">
              <label>自动备份保留</label>
              <select class="select" v-model.number="settingsDraft.autoBackupKeep" aria-label="自动备份保留份数">
                <option v-for="item in AUTO_BACKUP_KEEP_OPTIONS" :key="item.value" :value="item.value">{{ item.label }}</option>
              </select>
              <span class="field-hint">每天一份；调小后在下一次备份时删除更早的备份</span>
            </div>
          </div>
        </div>
        <div v-show="settingsTab === 'review'" class="settings-pane" role="tabpanel">
          <!-- 今日回顾 / 每周回顾（v3.2.2，本机设置） -->
          <div id="review-settings" class="modal-section">
            <div class="form-row compact">
              <label>回顾</label>
              <label title="每天第一次打开主窗口时，弹出昨天完成了什么、逾期什么、今天要做什么">
                <input type="checkbox" v-model="reviewDraft.onFirstOpen" /> 每天首次打开时弹出昨日回顾
              </label>
              <label><input type="checkbox" v-model="reviewDraft.weekly" /> 每周首次打开时弹出上周回顾</label>
            </div>
            <div class="form-row compact">
              <label>下班时间</label>
              <DateTimeInput type="time" v-model="reviewDraft.offworkTime" label="下班时间" style="width: 130px" />
              <button v-if="reviewDraft.offworkTime" type="button" class="button secondary" @click="reviewDraft.offworkTime = ''">不设置</button>
              <label :title="reviewDraft.offworkTime ? '按法定节假日与调休判断' : '先设置下班时间'">
                <input type="checkbox" v-model="reviewDraft.workdaysOnly" :disabled="!reviewDraft.offworkTime" /> 只在工作日
              </label>
              <button type="button" class="button secondary" @click="handleOpenReview">查看今日回顾</button>
            </div>
            <div class="form-row compact">
              <span class="field-hint">
                {{ reviewDraft.offworkTime ? `每天 ${reviewDraft.offworkTime} 弹出今日回顾并显示主窗口，一天只弹一次` : "设置下班时间后，到点会弹出今日回顾" }}
              </span>
            </div>
          </div>
        </div>
        <div v-show="settingsTab === 'localApi'" class="settings-pane" role="tabpanel">
          <LocalApiSettings />
        </div>
        <div v-show="settingsTab === 'update'" class="settings-pane" role="tabpanel">
          <SoftwareUpdateSettings :app-version="appVersion" />
        </div>
      </div>
    </div>
  </Modal>
</template>

<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Modal from "./Modal.vue";
import SkinPicker from "./SkinPicker.vue";
import SoftwareUpdateSettings from "./SoftwareUpdateSettings.vue";
import LocalApiSettings from "./LocalApiSettings.vue";
import { api } from "../api";
import { errorMessage, formatDateTime } from "../format";
import { formatYearRange } from "../recurring";
import { formatQuietHoursHint } from "../quietHours";
import DateTimeInput from "./DateTimeInput.vue";
import { acceleratorFromEvent, formatAccelerator } from "../shortcut";
import { useAppData } from "../composables/useAppData";
import { useCloud } from "../composables/useCloud";
import { useSettings } from "../composables/useSettings";
import { useReview } from "../composables/useReview";
import type { NetworkStatus, ProxyMode, ReviewPrefs } from "../types";
import { useUiPrefs } from "../composables/useUiPrefs";
import { useUpdater } from "../composables/useUpdater";
import { formatMergeProgress, isInsecureRemoteUrl } from "../cloudMode";
import { syncStateLabel } from "../syncStatus";
import { playChime } from "../notificationSound";
import { SHORTCUT_HELP } from "../keyboard";
import { SETTINGS_TABS } from "../settingsTabs";
import { AUTO_BACKUP_KEEP_OPTIONS, COMPLETED_RETENTION_OPTIONS, completedRetentionHint } from "../retention";
import {
  ATTENTION_COLOR_PRESETS,
  ATTENTION_EFFECT_OPTIONS,
  ATTENTION_INTENSITY_MAX,
  ATTENTION_INTENSITY_MIN,
  ATTENTION_REPEAT_LIMIT_OPTIONS,
  ATTENTION_REPEAT_OPTIONS,
  NOTIFICATION_SCALE_DEFAULT,
  NOTIFICATION_SCALE_MAX,
  NOTIFICATION_SCALE_MIN,
  NOTIFICATION_SCREEN_OPTIONS,
  attentionColorLabel,
  attentionEffectHint,
  attentionIntensityLabel,
  attentionRepeatHint,
  normalizeAttentionColor
} from "../attentionEffect";

defineProps<{ appVersion: string }>();

const {
  settingsOpen,
  settingsDraft,
  settingsTab,
  quickAddShortcutError,
  applyQuickAddShortcut,
  openData
} = useSettings();
const {
  cloudStatus,
  cloudMerging,
  syncIndicator,
  isCloudMode,
  isAdmin,
  modeSwitching,
  refreshCloudStatus,
  syncCloudNow,
  reconnectCloud,
  openLoginModal,
  startSwitchToCloud,
  startSwitchToLocal,
  logoutCloud,
  openAdminUsers,
  openProfileModal
} = useCloud();

const serverUrlInput = ref("");
const serverTesting = ref(false);
const serverSaving = ref(false);
const serverHint = ref("");
const serverHintError = ref(false);

const defaultServerUrl = computed(
  () => cloudStatus.value?.defaultServerUrl || "http://104.168.101.151:8080"
);
const insecureServerWarning = computed(() =>
  isInsecureRemoteUrl(serverUrlInput.value.trim() || defaultServerUrl.value)
);

// 网络代理（v3.2.5）：默认不使用代理；跟随系统时读取环境变量与系统“手动代理”设置（不支持 PAC 脚本），改了立即生效。
const networkStatus = ref<NetworkStatus | null>(null);
const proxySaving = ref(false);
const proxyHint = computed(() => {
  const status = networkStatus.value;
  if (!status) return "";
  if (status.proxyMode === "none") return "云端同步、聊天与更新下载一律直连";
  return status.effectiveProxy ? `当前经 ${status.effectiveProxy} 访问云端` : "系统未设置代理，当前直连";
});
const loadNetworkStatus = async () => {
  try {
    networkStatus.value = await api.getNetworkStatus();
  } catch (error) {
    console.error("[settings] 读取网络状态失败", error);
  }
};
const handleProxyModeChange = async (mode: ProxyMode) => {
  proxySaving.value = true;
  try {
    networkStatus.value = await api.setNetworkProxyMode(mode);
  } catch (error) {
    serverHintError.value = true;
    serverHint.value = `修改网络代理失败：${errorMessage(error)}`;
  } finally {
    proxySaving.value = false;
  }
};

const { loadStatus: loadReviewStatus, saveReviewPrefs, openReview } = useReview();
const saving = ref(false);
const saveError = ref("");
// 打开设置时的开机自启状态：没改就不再写一次系统自启项（可能被安全软件拦截）。
let savedAutoStart = false;
const reviewDraft = ref<ReviewPrefs>({ onFirstOpen: true, weekly: true, offworkTime: "", workdaysOnly: true });

watch(settingsOpen, open => {
  if (open) return;
  // 透明度拖动时只是预览：没保存就关闭时恢复（保存时草稿已是新值）。
  windowOpacity.value = settingsDraft.windowOpacity;
  stickyNoteOpacity.value = settingsDraft.stickyNoteOpacity;
});
watch(settingsOpen, async open => {
  if (open) {
    saveError.value = "";
    popupPreviewError.value = "";
    savedAutoStart = settingsDraft.autoStartEnabled;
    serverUrlInput.value = settingsDraft.cloudServerUrl || "";
    serverHint.value = "";
    serverHintError.value = false;
    void loadNetworkStatus();
    try {
      reviewDraft.value = { ...(await loadReviewStatus()).prefs };
    } catch (error) {
      console.error("[settings] 读取回顾设置失败", error);
    }
  }
});

const handleOpenReview = async () => {
  settingsOpen.value = false;
  await openReview("day");
};

const handleSelectMode = async (target: "local" | "cloud") => {
  if (target === "cloud" && !isCloudMode.value) {
    settingsOpen.value = false;
    await startSwitchToCloud();
  } else if (target === "local" && isCloudMode.value) {
    settingsOpen.value = false;
    await startSwitchToLocal();
  }
};

const handleReconnect = async () => {
  serverHint.value = "";
  serverHintError.value = false;
  try {
    await reconnectCloud();
    serverHint.value = "正在重新连接云端…";
  } catch (error) {
    serverHintError.value = true;
    serverHint.value = `重连失败：${errorMessage(error)}`;
  }
};

const handleManualSync = async () => {
  serverHint.value = "";
  serverHintError.value = false;
  try {
    await syncCloudNow();
    serverHint.value = "同步完成";
  } catch (error) {
    serverHintError.value = true;
    serverHint.value = `同步失败：${errorMessage(error)}`;
  }
};

const handleLogout = async () => {
  // 桌面端的 confirm 由对话框插件接管，返回 Promise；不等待的话会直接当成已确认。
  if (!(await confirm("退出登录将吊销当前会话并清理本机账号缓存，确认退出？"))) {
    return;
  }
  try {
    await logoutCloud();
    serverHint.value = "已退出云端账号";
    serverHintError.value = false;
  } catch (error) {
    serverHintError.value = true;
    serverHint.value = `退出失败：${errorMessage(error)}`;
  }
};

const handleTestServerUrl = async () => {
  serverTesting.value = true;
  serverHint.value = "";
  serverHintError.value = false;
  try {
    const res = await api.cloudTestConnection(serverUrlInput.value.trim());
    serverHint.value = `连接成功（服务端 v${res.version}，Schema ${res.schemaVersion}）`;
  } catch (error) {
    serverHintError.value = true;
    serverHint.value = errorMessage(error);
  } finally {
    serverTesting.value = false;
  }
};

const handleSaveServerUrl = async () => {
  serverSaving.value = true;
  serverHint.value = "";
  serverHintError.value = false;
  try {
    const status = await api.cloudSetServerUrl(serverUrlInput.value.trim());
    cloudStatus.value = status;
    settingsDraft.cloudServerUrl = serverUrlInput.value.trim();
    serverHint.value = "服务端地址已更新";
  } catch (error) {
    serverHintError.value = true;
    serverHint.value = errorMessage(error);
  } finally {
    serverSaving.value = false;
  }
};

const handleRestoreDefaultServer = async () => {
  serverUrlInput.value = "";
  await handleSaveServerUrl();
};
const { uiScale, windowOpacity, stickyNoteOpacity } = useUiPrefs();
const { adminReleasesOpen } = useUpdater();

type ShortcutField = "quickAdd" | "stickyToggle" | "mainWindow" | "chat" | "screenshot";
// 不支持截图的系统不显示它的快捷键（v3.2.16）。
const screenshotAvailable = ref(false);
api
  .screenshotSupported()
  .then(value => (screenshotAvailable.value = value))
  .catch(error => console.warn("[settings] 检查截图支持失败", error));
const shortcutRecording = ref<ShortcutField | null>(null);
const uiScalePercent = computed(() => Math.round(uiScale.value * 100));
const windowOpacityPercent = computed(() => Math.round(windowOpacity.value * 100));
const stickyNoteOpacityPercent = computed(() => Math.round(stickyNoteOpacity.value * 100));
// 节假日数据：显示已覆盖的年份与最近一次手动检查的结果。
const { holidayYears, loadHolidayYears } = useAppData();
const holidayChecking = ref(false);
const holidayCheckMessage = ref("");
const holidayCheckError = ref(false);
const holidayHint = computed(() => {
  if (holidayCheckMessage.value) {
    return holidayCheckMessage.value;
  }
  return holidayYears.value.length
    ? `已有 ${formatYearRange(holidayYears.value)}的法定节假日安排，每天从项目仓库检查一次`
    : "暂无节假日数据，每天从项目仓库检查一次";
});
const handleCheckHolidays = async () => {
  holidayChecking.value = true;
  holidayCheckError.value = false;
  try {
    const result = await api.checkHolidayUpdates();
    holidayYears.value = result.years;
    holidayCheckMessage.value = result.changed
      ? `已更新，现有 ${formatYearRange(result.years)}的节假日安排`
      : `已是最新（${formatYearRange(result.years)}）`;
  } catch (error) {
    holidayCheckError.value = true;
    holidayCheckMessage.value = `检查失败：${errorMessage(error)}`;
    try {
      await loadHolidayYears();
    } catch {
      // 忽略：只影响提示文案。
    }
  } finally {
    holidayChecking.value = false;
  }
};

// 吸附挂在 Windows 的系统移动循环上判断拖动结束，其他平台交给窗口管理器。
const isWindows = typeof navigator !== "undefined" && /windows/i.test(navigator.userAgent);
const taskbarLabel = isWindows || typeof navigator === "undefined" || !/Mac/i.test(navigator.platform || navigator.userAgent) ? "任务栏" : "程序坞";
const stickySnapHint = isWindows
  ? "拖到屏幕边缘或其他便签旁时自动对齐，拖出屏幕时收回到边缘；松开时按住 Alt 不吸附"
  : "仅在 Windows 上生效";
// 全屏提醒效果：Linux 的透明窗口首帧后不重绘，目前只在 Windows 上播放。
const attentionPreviewing = ref(false);
const attentionPreviewError = ref("");
const attentionHint = computed(() => {
  if (attentionPreviewError.value) {
    return attentionPreviewError.value;
  }
  const hint = attentionEffectHint(settingsDraft.attentionEffect, settingsDraft.attentionUntilHandled);
  return isWindows || settingsDraft.attentionEffect === "off" ? hint : `${hint}（目前只支持 Windows）`;
});
const attentionColor = computed(() => normalizeAttentionColor(settingsDraft.attentionColor));
const attentionColorCustom = computed(
  () => !ATTENTION_COLOR_PRESETS.some(item => item.value === attentionColor.value)
);
// 取色器显示当前自选颜色；尚未自选时从默认蓝开始。
const attentionColorPickerValue = computed(() => (attentionColorCustom.value ? attentionColor.value : "#4f7cff"));
const handlePreviewAttention = async () => {
  attentionPreviewing.value = true;
  attentionPreviewError.value = "";
  try {
    await api.previewAttention({
      effect: settingsDraft.attentionEffect,
      untilHandled: settingsDraft.attentionUntilHandled,
      intensity: settingsDraft.attentionIntensity,
      color: settingsDraft.attentionColor,
      screen: settingsDraft.notificationScreen,
      theme: settingsDraft.notificationTheme
    });
  } catch (error) {
    attentionPreviewError.value = `预览失败：${errorMessage(error)}`;
  } finally {
    // 防止连点重复播放。
    window.setTimeout(() => (attentionPreviewing.value = false), 1500);
  }
};
watch(
  () => [settingsDraft.attentionEffect, settingsDraft.attentionUntilHandled],
  () => (attentionPreviewError.value = "")
);
const popupPreviewError = ref("");
const handlePreviewPopup = async () => {
  popupPreviewError.value = "";
  try {
    await api.previewNotificationPopup(settingsDraft.notificationScale, settingsDraft.notificationScreen);
  } catch (error) {
    popupPreviewError.value = `预览失败：${errorMessage(error)}`;
  }
};
const quietHoursHint = computed(() =>
  formatQuietHoursHint(settingsDraft.quietHoursStart, settingsDraft.quietHoursEnd)
);

const handleShortcutKeydown = (event: KeyboardEvent, field: ShortcutField) => {
  const target = event.target as HTMLInputElement | null;
  if (event.key === "Escape") {
    target?.blur();
    return;
  }
  const accelerator = acceleratorFromEvent(event);
  if (!accelerator) {
    return;
  }
  if (field === "quickAdd") {
    settingsDraft.quickAddShortcut = accelerator;
  } else if (field === "stickyToggle") {
    settingsDraft.stickyToggleShortcut = accelerator;
  } else if (field === "chat") {
    settingsDraft.chatShortcut = accelerator;
  } else if (field === "screenshot") {
    settingsDraft.screenshotShortcut = accelerator;
  } else {
    settingsDraft.mainWindowShortcut = accelerator;
  }
  target?.blur();
};

// 保存（v3.2.19 重写）：任何一步失败都在按钮旁写明原因。主体没保存成功时停在原处；
// 主体已保存、附带的几步（快捷键、开机自启、回顾）失败时列出来，其余照常生效。
const saveSettings = async () => {
  if (saving.value) return;
  saveError.value = "";
  if (!Number.isInteger(settingsDraft.snoozeMinutes) || settingsDraft.snoozeMinutes < 1) {
    settingsTab.value = "reminder";
    saveError.value = "“稍后提醒分钟数”需为不小于 1 的整数";
    return;
  }
  saving.value = true;
  try {
    settingsDraft.windowOpacity = windowOpacity.value;
    settingsDraft.stickyNoteOpacity = stickyNoteOpacity.value;
    const autoStart = settingsDraft.autoStartEnabled;
    try {
      // 自启项由后面单独的一步写入，失败时不能先记成已开启。
      await api.saveSettings({ ...settingsDraft, autoStartEnabled: savedAutoStart });
    } catch (error) {
      saveError.value = `保存失败：${errorMessage(error)}`;
      return;
    }
    const failures: string[] = [];
    // 已经提示过的同一个快捷键冲突不再拦着不关（原因仍显示在“快捷键”分页）。
    const knownShortcutError = quickAddShortcutError.value;
    if (!(await applyQuickAddShortcut()) && quickAddShortcutError.value !== knownShortcutError) {
      failures.push(quickAddShortcutError.value);
    }
    if (autoStart !== savedAutoStart) {
      try {
        await api.setAutoStart(autoStart);
        savedAutoStart = autoStart;
      } catch (error) {
        settingsDraft.autoStartEnabled = savedAutoStart;
        failures.push(`开机自启修改失败（可能被安全软件拦截）：${errorMessage(error)}`);
      }
    }
    try {
      await saveReviewPrefs({ ...reviewDraft.value });
    } catch (error) {
      failures.push(`回顾设置保存失败：${errorMessage(error)}`);
    }
    if (failures.length) {
      saveError.value = `其他设置已保存，但${failures.join("；")}`;
      return;
    }
    settingsOpen.value = false;
  } finally {
    saving.value = false;
  }
  try {
    await refreshCloudStatus();
  } catch (error) {
    console.error("[settings] 刷新云端状态失败", error);
  }
};
</script>

<style scoped>
.settings-layout {
  display: flex;
  gap: 18px;
  min-height: min(520px, calc(100vh - 220px));
}

.settings-nav {
  flex: 0 0 132px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding-right: 12px;
  border-right: 1px solid var(--border);
}

.settings-nav-item {
  min-height: 32px;
  padding: 0 12px;
  border: 1px solid transparent;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-muted);
  font-family: inherit;
  font-size: var(--font-body);
  font-weight: var(--weight-semibold);
  text-align: left;
  white-space: nowrap;
  cursor: pointer;
  transition: background 0.16s ease, color 0.16s ease, border-color 0.16s ease;
}

.settings-nav-item:hover {
  background: var(--bg-hover);
  color: var(--text-title);
}

.settings-nav-item.active {
  background: var(--primary-soft);
  border-color: transparent;
  color: var(--primary-text);
}

.settings-panel {
  flex: 1;
  min-width: 0;
}

.settings-pane > :first-child {
  margin-top: 0;
}

@media (max-width: 980px) {
  .settings-layout {
    flex-direction: column;
    gap: 12px;
    min-height: 0;
  }

  .settings-nav {
    flex: none;
    flex-direction: row;
    overflow-x: auto;
    padding: 0 0 8px;
    border-right: none;
    border-bottom: 1px solid var(--border);
  }

  .settings-nav-item {
    flex-shrink: 0;
  }
}

.attention-swatches {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.attention-swatch {
  width: 22px;
  height: 22px;
  padding: 0;
  border: 2px solid var(--bg-surface);
  border-radius: 50%;
  box-shadow: 0 0 0 1px var(--border-strong);
  cursor: pointer;
  transition: box-shadow 0.15s ease, transform 0.15s ease;
}

.attention-swatch.is-default {
  background: var(--attention-glow);
}

.attention-swatch:hover:not(:disabled) {
  transform: scale(1.1);
}

.attention-swatch.active {
  box-shadow: 0 0 0 2px var(--primary);
}

.attention-swatch:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}

.attention-swatch:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

/* 自选颜色：原生取色器，去掉内边距与边框，显示成与预设一致的圆点；未自选时为虚线圈。 */
.attention-swatch.is-custom {
  appearance: none;
  -webkit-appearance: none;
  background: transparent;
  overflow: hidden;
}

.attention-swatch.is-custom:not(.active) {
  border-style: dashed;
  border-color: var(--text-faint);
  box-shadow: none;
}

.attention-swatch.is-custom::-webkit-color-swatch-wrapper {
  padding: 0;
}

.attention-swatch.is-custom::-webkit-color-swatch {
  border: none;
  border-radius: 50%;
}

.shortcut-help-row {
  align-items: flex-start;
}

.shortcut-help {
  display: grid;
  grid-template-columns: max-content 1fr;
  gap: 7px 14px;
  margin: 0;
  font-size: var(--font-meta);
  color: var(--text-muted);
}

.shortcut-help dd {
  margin: 0;
  line-height: 20px;
}

.shortcut-help kbd {
  display: inline-block;
  font-family: var(--font-sans);
  font-size: var(--font-caption);
  font-weight: 600;
  padding: 1px 7px;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-mini);
  box-shadow: 0 1.5px 0 var(--border-strong);
  color: var(--text-title);
  background: var(--bg-surface);
}
</style>
