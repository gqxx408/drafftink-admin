<script setup lang="ts">
/**
 * 成绩网格：单元格的值与校验完全由 props/emits 驱动。
 * 不查库、不算总分——那是 admin/core 的职责。
 * 宿主传入 rows/columns/cells，编辑后发 update:cell，由宿主决定如何落库。
 */
export interface ScoreCell {
  studentId: string
  itemId: string
  value: number | null
  /** 由宿主计算的校验结果，组件只展示 */
  invalid?: boolean
}

defineProps<{
  rows: { id: string; label: string }[]
  columns: { id: string; label: string }[]
  cells: ScoreCell[]
  readonly?: boolean
}>()

defineEmits<{
  (e: 'update:cell', cell: ScoreCell): void
}>()

function cellFor(studentId: string, itemId: string, cells: ScoreCell[]): ScoreCell {
  return cells.find((c) => c.studentId === studentId && c.itemId === itemId) ?? {
    studentId,
    itemId,
    value: null,
  }
}
</script>

<template>
  <table class="dt-score-grid">
    <thead>
      <tr>
        <th scope="col">学生</th>
        <th v-for="col in columns" :key="col.id" scope="col">{{ col.label }}</th>
      </tr>
    </thead>
    <tbody>
      <tr v-for="row in rows" :key="row.id">
        <th scope="row">{{ row.label }}</th>
        <td v-for="col in columns" :key="col.id">
          <input
            :value="cellFor(row.id, col.id, cells).value ?? ''"
            type="number"
            :disabled="readonly"
            :aria-invalid="cellFor(row.id, col.id, cells).invalid ? 'true' : undefined"
            @change="
              $emit('update:cell', {
                studentId: row.id,
                itemId: col.id,
                value: ($event.target as HTMLInputElement).value === ''
                  ? null
                  : Number(($event.target as HTMLInputElement).value),
              })
            "
          />
        </td>
      </tr>
    </tbody>
  </table>
</template>

<style scoped>
.dt-score-grid { border-collapse: collapse; width: 100%; font-size: 14px; }
.dt-score-grid th, .dt-score-grid td { border: 1px solid var(--dt-border, #ccc); padding: 4px 8px; text-align: left; }
.dt-score-grid input { width: 5em; border: 1px solid transparent; background: transparent; color: inherit; }
.dt-score-grid input[aria-invalid='true'] { border-color: var(--dt-error, #c62828); }
</style>
