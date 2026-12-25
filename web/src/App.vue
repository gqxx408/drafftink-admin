<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { api, ApiError, type AuditEntry } from './api'
import TimetableView from './views/TimetableView.vue'
import AttendanceView from './views/AttendanceView.vue'
import GradeView from './views/GradeView.vue'
import AssetView from './views/AssetView.vue'

const loggedIn = ref(false)
const username = ref('')
const actorId = ref('')
const tab = ref<'timetable' | 'attendance' | 'grade' | 'asset' | 'audit'>('timetable')
const loginUser = ref('')
const loginPass = ref('')
const busy = ref(false)
const error = ref('')
const loginUnavailable = ref(false)
const audit = ref<AuditEntry[]>([])

async function login() {
  if (!loginUser.value.trim() || !loginPass.value) {
    error.value = '请输入用户名和密码'
    return
  }
  busy.value = true
  error.value = ''
  try {
    const result = await api.login(loginUser.value.trim(), loginPass.value)
    username.value = result.username
    loggedIn.value = true
    loginPass.value = ''
    await loadAudit()
  } catch (e) {
    error.value = e instanceof ApiError && e.status === 401
      ? '用户名或密码错误'
      : (e as Error).message
  } finally {
    busy.value = false
  }
}

async function logout() {
  await api.logout()
  loggedIn.value = false
  username.value = ''
  actorId.value = ''
  audit.value = []
  loginPass.value = ''
}

async function loadAudit() {
  try {
    audit.value = await api.audit()
  } catch (e) {
    if (e instanceof ApiError && e.status === 401) {
      loggedIn.value = false
    }
    error.value = (e as Error).message
  }
}

onMounted(async () => {
  try {
    const s = await api.session()
    actorId.value = s.actorId
    username.value = s.actorId
    loggedIn.value = true
    await loadAudit()
  } catch (e) {
    if (e instanceof ApiError && e.status === 404) {
      loginUnavailable.value = true
      error.value = '未配置 ID_BASE_URL，网页登录不可用；请配置后重启服务'
    }
  }
})
</script>

<template>
  <div class="shell">
    <header>
      <h1>drafftink 行政控制面板</h1>
      <div v-if="loggedIn" class="user">
        <span>已登录：{{ username }}</span>
        <button type="button" @click="logout">退出</button>
      </div>
    </header>

    <div v-if="!loggedIn" class="login">
      <h2>登录</h2>
      <p v-if="!loginUnavailable">使用 drafftink-id 账号登录，身份由统一身份服务校验。</p>
      <template v-if="!loginUnavailable">
        <label>用户名 <input v-model="loginUser" type="text" autocomplete="username" /></label>
        <label>密码 <input v-model="loginPass" type="password" autocomplete="current-password" /></label>
        <button type="button" :disabled="busy" @click="login">{{ busy ? '登录中…' : '进入' }}</button>
      </template>
      <p v-if="error" class="error">{{ error }}</p>
    </div>

    <template v-else>
      <nav>
        <button type="button" :class="{ active: tab === 'timetable' }" @click="tab = 'timetable'">课表</button>
        <button type="button" :class="{ active: tab === 'attendance' }" @click="tab = 'attendance'">考勤</button>
        <button type="button" :class="{ active: tab === 'grade' }" @click="tab = 'grade'">成绩</button>
        <button type="button" :class="{ active: tab === 'asset' }" @click="tab = 'asset'">资产</button>
        <button type="button" :class="{ active: tab === 'audit' }" @click="tab = 'audit'; loadAudit()">审计</button>
      </nav>

      <main>
        <TimetableView v-if="tab === 'timetable'" />
        <AttendanceView v-else-if="tab === 'attendance'" />
        <GradeView v-else-if="tab === 'grade'" />
        <AssetView v-else-if="tab === 'asset'" />
        <section v-else>
          <h2>审计日志（append-only）</h2>
          <table>
            <thead><tr><th>时间</th><th>操作人</th><th>动作</th><th>对象</th><th>变更</th></tr></thead>
            <tbody>
              <tr v-for="a in audit" :key="a.auditId">
                <td>{{ a.occurredAt }}</td><td>{{ a.actorId }}</td><td>{{ a.action }}</td><td>{{ a.targetId }}</td>
                <td>
                  <details v-if="a.beforeJson || a.afterJson">
                    <summary>查看</summary>
                    <pre class="audit-diff">前：{{ a.beforeJson ?? '（新建）' }}
后：{{ a.afterJson ?? '（删除）' }}</pre>
                  </details>
                  <span v-else class="hint">—</span>
                </td>
              </tr>
              <tr v-if="!audit.length"><td colspan="5" class="empty">暂无审计记录</td></tr>
            </tbody>
          </table>
        </section>
      </main>
    </template>
  </div>
</template>

<style>
:root { font-family: system-ui, sans-serif; color: var(--fg, #1a1a1a); background: var(--bg, #fff); }
body { margin: 0; }
.shell { max-width: 1080px; margin: 0 auto; padding: 20px; }
header { display: flex; justify-content: space-between; align-items: center; border-bottom: 1px solid #ddd; }
h1 { font-size: 18px; font-weight: 500; }
h2 { font-size: 15px; font-weight: 500; }
h3 { font-size: 13px; font-weight: 500; margin-top: 20px; }
nav { display: flex; gap: 8px; margin: 16px 0; }
nav button { padding: 6px 14px; border: 1px solid #ccc; background: transparent; border-radius: 6px; cursor: pointer; }
nav button.active { border-color: #1565c0; color: #1565c0; }
section { border: 1px solid #ddd; border-radius: 8px; padding: 16px; }
.bar { display: flex; flex-wrap: wrap; gap: 10px; align-items: center; margin: 12px 0; }
label { font-size: 13px; display: inline-flex; align-items: center; gap: 4px; }
input, select, textarea { border: 1px solid #ccc; border-radius: 4px; padding: 4px 6px; font: inherit; }
textarea { width: 100%; }
button { cursor: pointer; }
table { border-collapse: collapse; width: 100%; font-size: 13px; margin-top: 8px; }
th, td { border: 1px solid #ddd; padding: 5px 8px; text-align: left; }
.error { color: #c62828; }
.hint { color: #666; font-size: 12px; }
.audit-diff { white-space: pre-wrap; word-break: break-all; max-width: 420px; margin: 4px 0 0; font-size: 12px; }
.empty { color: #888; text-align: center; }
</style>
