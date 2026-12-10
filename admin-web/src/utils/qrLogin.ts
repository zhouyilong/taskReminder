// 扫码登录的纯函数（v3.2.7）：与桌面端共用 `src/qrLogin.ts`（二维码矩阵、状态文案、倒计时）。
export {
  AUTH_FEATURE_QR_LOGIN,
  isFinalQrStatus,
  qrClockSkew,
  qrSecondsLeft,
  qrStatusView,
  qrSvg,
  supportsQrLogin,
  type QrStatusView,
  type QrSvg
} from "../../../src/qrLogin";
