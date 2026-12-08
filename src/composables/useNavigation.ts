// 跨组件请求切换页签（v3.2.2）：如右键菜单“开始专注”后跳到专注页。App.vue 监听并切换。
import { ref } from "vue";
import type { TabKey } from "../navigation";

const requestedTab = ref<TabKey | null>(null);

export const useNavigation = () => ({
  requestedTab,
  navigateTo: (tab: TabKey) => {
    requestedTab.value = tab;
  },
});
