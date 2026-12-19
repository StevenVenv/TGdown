<script setup lang="ts">
import { computed, defineAsyncComponent, ref } from 'vue'
import { ElTabPane, ElTabs } from 'element-plus'

const activeTab = ref('app')

const panels = {
  app: defineAsyncComponent(() => import('@/views/Tg/AppConfig/AppConfig.vue')),
  account: defineAsyncComponent(() => import('@/views/Tg/TgUser/TgUser.vue')),
  bot: defineAsyncComponent(() => import('@/views/Tg/TgBot/TgBot.vue')),
  proxy: defineAsyncComponent(() => import('@/views/Tg/Proxy/Proxy.vue'))
}

const activePanel = computed(() => panels[activeTab.value as keyof typeof panels])
</script>

<template>
  <div class="tg-account-settings">
    <ElTabs v-model="activeTab" type="border-card" class="tg-account-settings__tabs">
      <ElTabPane name="app" label="应用设置" />
      <ElTabPane name="account" label="TG 账号" />
      <ElTabPane name="bot" label="机器人" />
      <ElTabPane name="proxy" label="代理设置" />
    </ElTabs>
    <div class="tg-account-settings__panel">
      <component :is="activePanel" />
    </div>
  </div>
</template>

<style lang="less">
.tg-account-settings {
  min-width: 0;
}

.tg-account-settings__tabs {
  margin-bottom: 12px;
}

.tg-account-settings__panel {
  min-width: 0;
}
</style>
