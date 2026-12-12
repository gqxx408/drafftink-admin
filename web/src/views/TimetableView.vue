<script setup lang="ts">
import { ref } from 'vue'
import { api, type TimetableEntry } from '../api'

const schoolId = ref('school-1')
const classId = ref('class-1')
const entries = ref<TimetableEntry[]>([])
const error = ref('')
const draft = ref<TimetableEntry>({
  entryId: '',
  schoolId: 'school-1',
  classId: 'class-1',
  subjectId: 'math',
  teacherId: '',
  weekday: 1,
  periodIndex: 1,
  room: '',
  version: 0,
})

async function load() {
  error.value = ''
  try {
    entries.value = await api.timetable.list(schoolId.value, classId.value)
  } catch (e) {
    error.value = (e as Error).message
  }
}

async function save() {
  error.value = ''
  try {
    draft.value.schoolId = schoolId.value
    draft.value.classId = classId.value
    await api.timetable.put(draft.value)
    draft.value = { ...draft.value, entryId: '', teacherId: '' }
    await load()
  } catch (e) {
    error.value = (e as Error).message
  }
}
</script>

<template>
  <section>
    <h2>课表（主数据）</h2>
    <div class="bar">
      <label>学校 <input v-model="schoolId" /></label>
      <label>班级 <input v-model="classId" /></label>
      <button type="button" @click="load">加载</button>
    </div>
    <p v-if="error" class="error">{{ error }}</p>
    <table>
      <thead>
        <tr><th>星期</th><th>第几节</th><th>学科</th><th>教师</th><th>教室</th><th>版本</th></tr>
      </thead>
      <tbody>
        <tr v-for="e in entries" :key="e.entryId">
          <td>{{ e.weekday }}</td><td>{{ e.periodIndex }}</td><td>{{ e.subjectId }}</td>
          <td>{{ e.teacherId }}</td><td>{{ e.room ?? '—' }}</td><td>v{{ e.version }}</td>
        </tr>
        <tr v-if="!entries.length"><td colspan="6" class="empty">暂无课表</td></tr>
      </tbody>
    </table>
    <div class="bar">
      <label>星期 <input v-model.number="draft.weekday" type="number" min="1" max="7" /></label>
      <label>节次 <input v-model.number="draft.periodIndex" type="number" min="1" /></label>
      <label>学科 <input v-model="draft.subjectId" /></label>
      <label>教师 ID <input v-model="draft.teacherId" /></label>
      <label>教室 <input v-model="draft.room" /></label>
      <button type="button" @click="save">新增 / 更新</button>
    </div>
  </section>
</template>
