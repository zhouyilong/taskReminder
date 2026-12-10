# 扫码登录：手机 App 对接说明（v3.2.7）

本文给手机 App 项目使用：已登录的手机 App 扫描桌面客户端或 Web 管理后台上的二维码，在手机上确认后，桌面端 / 后台自动登录同一账号。服务端从 **3.2.7** 起提供以下接口。

---

## 一、整体流程

```
桌面端 / 后台（发起方）                服务端                         手机 App（已登录）
─────────────────────               ──────                         ─────────────────
POST /auth/qr/sessions  ─────────▶  创建会话（2 分钟有效）
显示二维码 qrContent     ◀─────────  sessionId、pollToken、qrContent
POST /auth/qr/poll（长轮询）▶ 等待…
                                                    ◀───────────  扫码，解析出 code
                                                    ◀───────────  POST /auth/qr/scan {code}
                        ◀── status=scanned ───────  返回发起方信息 ───────▶ 显示确认页
                                                    ◀───────────  POST /auth/qr/confirm {code}
                                                                  （或 /auth/qr/reject 取消）
POST /auth/qr/poll      ◀── status=confirmed + 令牌（只返回一次）
登录完成
```

手机 App 只需要实现右侧三个调用：**扫码（scan）→ 确认（confirm）或取消（reject）**。

## 二、二维码内容

```
taskreminder://qr-login?v=1&code=<随机码>
```

- `code`：32 位字母与数字（服务端只接受 16–64 位字母数字）。
- 二维码里**没有服务器地址和任何令牌**。App 只把 `code` 发给**自己当前登录的服务器**；对方服务器上不存在这个码时会返回“二维码无效或已过期”。
- 识别规则：以 `taskreminder://qr-login` 开头时解析查询参数 `code`；`v` 大于 1 时提示“请升级 App”。不是这个前缀的码，按普通二维码处理（或提示“不是任务提醒的登录二维码”）。
- 也可以直接把扫到的整段文本放进请求的 `code` 字段，服务端会自行解析。

## 三、前置条件

- 服务端版本：`GET /api/v1/health` 的 `authFeatures` 包含 `"auth.qr"` 时才支持扫码登录；不包含时在扫码页提示“服务器版本过旧，暂不支持扫码登录”。
- 手机 App 已登录：以下三个接口都要带 `Authorization: Bearer <访问令牌>`，401 时按 App 现有逻辑用刷新令牌续期后重试一次。

## 四、接口

所有接口前缀 `/api/v1`，请求与响应均为 JSON，字段为 camelCase。错误统一为 `{"code": "...", "message": "..."}`，`message` 可直接展示给用户。

### 4.1 扫码：`POST /auth/qr/scan`

请求：

```json
{ "code": "Ab3dEf6hIj9kLmN0pQrStUvWxYz12345" }
```

成功（200）：发起方信息，用于确认页展示。同一账号可以重复调用（例如确认页刷新）。

```json
{
  "status": "scanned",
  "clientKind": "desktop",
  "deviceName": "OFFICE-PC (Windows)",
  "ip": "203.0.113.8",
  "userAgent": "…",
  "createdAt": "2026-12-09T06:35:37.010Z",
  "expiresAt": "2026-12-09T06:37:37.010Z"
}
```

| 字段 | 说明 |
|---|---|
| `clientKind` | `desktop`（桌面客户端）或 `console`（Web 管理后台）；不认识的值按“其他设备”显示 |
| `deviceName` | 桌面端为“电脑名 (系统)”，后台为“Web 管理后台 · 浏览器 / 系统” |
| `ip` | 发起方 IP。后台经反向代理访问时可能是代理服务器地址 |
| `expiresAt` | 需在此之前确认（扫码后至少还有 60 秒） |

### 4.2 确认：`POST /auth/qr/confirm`

请求同上（`{ "code": "…" }`）。成功（200）返回 `{ "status": "confirmed" }`；重复确认也返回成功。确认后发起方在下一次轮询时完成登录。

### 4.3 取消：`POST /auth/qr/reject`

请求同上。成功（200）返回 `{ "status": "cancelled" }`，发起方显示“已在手机上取消登录”。用户在确认页点“取消”或直接返回时调用（返回时调用失败可忽略）。

### 4.4 错误码

| HTTP | 场景 | 建议提示 |
|---|---|---|
| 400 | 不是任务提醒的登录二维码 | “不是任务提醒的登录二维码” |
| 401 | 手机登录已失效 | 按 App 现有逻辑续期或回到登录页 |
| 403 | 后台二维码，但该账号没有后台访问权限；或账号被禁用 | 显示 `message` |
| 404 | 二维码无效、已过期、已被使用或已被取消 | “二维码已失效，请在电脑上刷新后重新扫描” |
| 409 | 已被其他账号扫描；没扫码就确认；已经确认过 | 显示 `message` |
| 429 | 操作太频繁（同一账号 10 秒内超过 20 次） | 显示 `message` |

## 五、确认页设计要求

1. **必须由用户主动点“确认登录”**，扫码后不得自动确认（防止被诱导扫别人的二维码，把自己的账号登录到对方电脑上）。
2. 醒目展示：登录到 **电脑客户端 / 管理后台**、设备名称、IP、请求时间，以及当前 App 登录的账号（昵称 / 用户名）。
3. 文案建议：“请确认是你本人在电脑上发起的登录。如果不是，请点取消。”
4. 按钮：主按钮“确认登录”，次按钮“取消”。确认成功后提示“已登录”并返回上一页。
5. 倒计时到 `expiresAt` 后禁用“确认登录”并提示二维码已过期。
6. `clientKind = console` 时额外提示“将登录任务提醒管理后台”。

## 六、安全说明（服务端已实现，供 App 参考）

- 随机码与轮询令牌分离：二维码只含 `code`，拿到它只能扫码 / 确认 / 取消；令牌只发给持有 `pollToken` 的发起方，且只发一次。
- 会话 2 分钟有效，一次性；服务端只保存 `code` 与 `pollToken` 的 SHA-256，服务重启后全部作废。
- 只有扫码的账号能确认；后台二维码在扫码和确认时都校验“后台访问”权限。
- 登录成功后发起方是一个新的登录会话，出现在“我的设备 / 会话”列表中，可单独下线；桌面端扫码登录写审计 `auth.qr_login`，后台扫码登录写 `auth.console_login`（`method: "qr"`）。

## 七、发起方接口（供参考，App 不需要实现）

| 接口 | 说明 |
|---|---|
| `POST /auth/qr/sessions` `{deviceId, deviceName}` | 匿名创建会话，返回 `sessionId`、`pollToken`、`code`、`qrContent`、`expiresAt`、`expiresInSeconds`；同一 IP 10 秒内最多 10 次 |
| `POST /auth/qr/poll` `{sessionId, pollToken, knownStatus?, waitSeconds?}` | 长轮询（最长 25 秒）：状态与 `knownStatus` 不同或超时才返回；`status` 为 `pending` / `scanned` / `confirmed` / `cancelled` / `expired`，`confirmed` 时带 `auth`（与密码登录相同的令牌响应）；会话不存在或令牌不符一律返回 `expired` |
| `POST /auth/qr/cancel` `{sessionId, pollToken}` | 发起方放弃（关闭登录框、刷新二维码） |

## 八、联调

1. 服务端升级到 3.2.7，确认健康接口 `authFeatures` 含 `auth.qr`。
2. 桌面端：登录框选“扫码登录”；后台：登录页选“扫码登录”。
3. 没有手机 App 时可用 `curl` 模拟手机：先用账号密码登录拿到访问令牌，再依次调用 `scan`、`confirm`（`code` 填二维码内容）。
