<script setup lang="ts">
import { Icon } from '@/components/Icon'

defineProps<{
  title: string
  description?: string
  icon?: string
}>()
</script>

<template>
  <section class="tg-page">
    <header class="tg-page__header">
      <div class="tg-page__identity">
        <Icon v-if="icon" :icon="icon" :size="24" aria-hidden="true" />
        <div class="tg-page__intro">
          <h1 class="tg-page__title">{{ title }}</h1>
          <p v-if="description" class="tg-page__description">{{ description }}</p>
        </div>
      </div>
      <div v-if="$slots.actions" class="tg-page__actions">
        <slot name="actions"></slot>
      </div>
    </header>
    <div class="tg-page__content">
      <slot></slot>
    </div>
  </section>
</template>

<style scoped lang="less">
.tg-page {
  min-width: 0;
  font-family: var(--el-font-family);
  padding: 24px;
  border: 1px solid var(--el-border-color-lighter);
  border-radius: 12px;
  background: var(--el-bg-color);
}

.tg-page__header {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 24px;
}

.tg-page__identity {
  flex: 1 1 280px;
  display: flex;
  align-items: flex-start;
  gap: 12px;
  min-width: 0;
}

.tg-page__intro,
.tg-page__content {
  min-width: 0;
}

.tg-page__title {
  margin: 0;
  color: var(--el-text-color-primary);
  font-size: 20px;
  font-weight: 600;
  line-height: 1.4;
}

.tg-page__description {
  margin: 6px 0 0;
  color: var(--el-text-color-secondary);
  font-size: 14px;
  line-height: 1.6;
  overflow-wrap: anywhere;
}

.tg-page__actions {
  align-items: center;
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.tg-page :deep(.el-table) {
  width: 100%;
  border-radius: 8px;
}

.tg-page :deep(.el-table th.el-table__cell) {
  background: var(--el-fill-color-light);
  color: var(--el-text-color-regular);
}

.tg-page__actions :deep(.el-button + .el-button) {
  margin-left: 0;
}

@media (max-width: 640px) {
  .tg-page :deep(.el-table__cell.is-fixed-column--right) {
    position: static !important;
  }

  .tg-page :deep(.el-table__cell.is-fixed-column--right::before) {
    display: none;
  }

  .tg-page :deep(.el-pagination) {
    flex-wrap: wrap;
    gap: 8px;
  }

  .tg-page :deep(.el-form--inline .el-form-item) {
    max-width: 100%;
    margin-right: 12px;
  }
}

@media (max-width: 600px) {
  .tg-page {
    padding: 16px;
  }

  .tg-page__header {
    margin-bottom: 16px;
  }
}
</style>
