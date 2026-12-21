<script setup lang="ts">
import { computed, ref } from 'vue'
import DtScoreGrid, { type ScoreCell } from '../components/DtScoreGrid.vue'
import { api, type GradeRecord, type ReviewApproval } from '../api'

const schoolId = ref('school-1')
const classId = ref('class-1')
const records = ref<GradeRecord[]>([])
const error = ref('')
const reviews = ref<ReviewApproval[]>([])

// 把成绩记录转成共享组件的行/列/单元格：一个考试名一列，一个学生一行。
const students = computed(() => [...new Set(records.value.map((r) => r.studentId))])
const exams = computed(() => [...new Set(records.value.map((r) => `${r.subjectId}/${r.examName}`))])
const rows = computed(() => students.value.map((id) => ({ id, label: id })))
const columns = computed(() => exams.value.map((id) => ({ id, label: id })))
const cells = computed<ScoreCell[]>(() =>
  records.value.map((r) => ({
    studentId: r.studentId,
    itemId: `${r.subjectId}/${r.examName}`,
    value: r.score,
    invalid: r.score > r.maxScore,
  })),
)

async function load() {
  error.value = ''
  try {
    records.value = await api.grades.list(schoolId.value, classId.value)
  } catch (e) {
    error.value = (e as Error).message
  }
}

async function onCell(cell: ScoreCell) {
  error.value = ''
  const [subjectId, examName] = cell.itemId.split('/')
  const existing = records.value.find(
    (r) => r.studentId === cell.studentId && r.subjectId === subjectId && r.examName === examName,
  )
  const record: GradeRecord = existing
    ? { ...existing, score: cell.value ?? 0 }
    : {
        recordId: '',
        schoolId: schoolId.value,
        classId: classId.value,
        subjectId,
        studentId: cell.studentId,
        examName,
        score: cell.value ?? 0,
        maxScore: 100,
        enteredBy: '',
        enteredAt: new Date().toISOString(),
        comment: null,
      }
  try {
    await api.grades.put(record)
    await load()
  } catch (e) {
    error.value = (e as Error).message
  }
}

async function publish(recordId: string) {
  error.value = ''
  try {
    reviews.value.push(await api.grades.publish(recordId))
  } catch (e) {
    error.value = (e as Error).message
  }
}

async function approve(operationId: string) {
  error.value = ''
  try {
    const result = await api.approve(operationId)
    reviews.value = reviews.value.map((r) => (r.operationId === operationId ? result : r))
  } catch (e) {
    error.value = (e as Error).message
  }
}

async function reject(operationId: string) {
  error.value = ''
  try {
    const result = await api.reject(operationId)
    reviews.value = reviews.value.map((r) => (r.operationId === operationId ? result : r))
  } catch (e) {
    error.value = (e as Error).message
  }
}

const draft = ref({ studentId: '', subjectId: 'math', examName: 'midterm', score: 0, maxScore: 100 })

async function addGrade() {
  error.value = ''
  try {
    await api.grades.put({
      recordId: '',
      schoolId: schoolId.value,
      classId: classId.value,
      subjectId: draft.value.subjectId,
      studentId: draft.value.studentId,
      examName: draft.value.examName,
      score: draft.value.score,
      maxScore: draft.value.maxScore,
      enteredBy: '',
      enteredAt: new Date().toISOString(),
      comment: null,
    })
    await load()
  } catch (e) {
    error.value = (e as Error).message
  }
}
</script>

<template>
  <section>
    <h2>成绩录入（L3）</h2>
    <div class="bar">
      <label>学校 <input v-model="schoolId" /></label>
      <label>班级 <input v-model="classId" /></label>
      <button type="button" @click="load">加载</button>
    </div>
    <p v-if="error" class="error">{{ error }}</p>
    <p class="hint">成绩网格组件只做展示，保存由本页调用 API 完成。</p>
    <DtScoreGrid :rows="rows" :columns="columns" :cells="cells" @update:cell="onCell" />
    <div class="bar">
      <label>学生 ID <input v-model="draft.studentId" /></label>
      <label>学科 <input v-model="draft.subjectId" /></label>
      <label>考试 <input v-model="draft.examName" /></label>
      <label>分数 <input v-model.number="draft.score" type="number" /></label>
      <label>满分 <input v-model.number="draft.maxScore" type="number" /></label>
      <button type="button" @click="addGrade">新增成绩</button>
    </div>
    <h3>发布复核（双人）</h3>
    <ul>
      <li v-for="r in reviews" :key="r.operationId">
        {{ r.operation }} → {{ r.targetId }}（{{ r.state }}）
        <template v-if="r.state === 'proposed'">
          <button type="button" @click="approve(r.operationId)">复核通过</button>
          <button type="button" @click="reject(r.operationId)">驳回</button>
        </template>
      </li>
      <li v-if="!reviews.length" class="empty">暂无复核申请</li>
    </ul>
    <h3>记录</h3>
    <table>
      <thead><tr><th>学生</th><th>学科</th><th>考试</th><th>分数</th><th>操作</th></tr></thead>
      <tbody>
        <tr v-for="r in records" :key="r.recordId">
          <td>{{ r.studentId }}</td><td>{{ r.subjectId }}</td><td>{{ r.examName }}</td>
          <td>{{ r.score }}/{{ r.maxScore }}</td>
          <td><button type="button" @click="publish(r.recordId)">申请发布</button></td>
        </tr>
      </tbody>
    </table>
  </section>
</template>
