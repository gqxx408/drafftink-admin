<script setup lang="ts">
import { ref } from 'vue'
import { api, type AttendanceRecord } from '../api'

const schoolId = ref('school-1')
const classId = ref('class-1')
const day = ref(new Date().toISOString().slice(0, 10))
const records = ref<AttendanceRecord[]>([])
const error = ref('')
const draft = ref({ studentId: '', periodIndex: 1, status: 'present' })

async function load() {
  error.value = ''
  try {
    records.value = await api.attendance.list(schoolId.value, classId.value, day.value)
  } catch (e) {
    error.value = (e as Error).message
  }
}

async function mark() {
  error.value = ''
  try {
    await api.attendance.mark({
      schoolId: schoolId.value,
      classId: classId.value,
      day: day.value,
      studentId: draft.value.studentId,
      periodIndex: draft.value.periodIndex,
      status: draft.value.status,
    })
    await load()
  } catch (e) {
    error.value = (e as Error).message
  }
}
</script>

<template>
  <section>
    <h2>考勤</h2>
    <div class="bar">
      <label>学校 <input v-model="schoolId" /></label>
      <label>班级 <input v-model="classId" /></label>
      <label>日期 <input v-model="day" type="date" /></label>
      <button type="button" @click="load">加载</button>
    </div>
    <p v-if="error" class="error">{{ error }}</p>
    <table>
      <thead><tr><th>学生</th><th>节次</th><th>状态</th><th>登记人</th></tr></thead>
      <tbody>
        <tr v-for="r in records" :key="r.recordId">
          <td>{{ r.studentId }}</td><td>{{ r.periodIndex }}</td><td>{{ r.status }}</td><td>{{ r.markedBy }}</td>
        </tr>
        <tr v-if="!records.length"><td colspan="4" class="empty">暂无考勤记录</td></tr>
      </tbody>
    </table>
    <div class="bar">
      <label>学生 ID <input v-model="draft.studentId" /></label>
      <label>节次 <input v-model.number="draft.periodIndex" type="number" min="1" /></label>
      <label>状态
        <select v-model="draft.status">
          <option value="present">出勤</option>
          <option value="late">迟到</option>
          <option value="absent">缺勤</option>
          <option value="leave">请假</option>
        </select>
      </label>
      <button type="button" @click="mark">登记</button>
    </div>
  </section>
</template>
