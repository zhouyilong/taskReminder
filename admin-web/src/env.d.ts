/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** 云端服务接口前缀，默认 `/api/v1`（同源，由 Nginx 反向代理）。 */
  readonly VITE_API_BASE_URL?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}

declare module "*.vue" {
  import type { DefineComponent } from "vue";
  const component: DefineComponent<object, object, unknown>;
  export default component;
}
