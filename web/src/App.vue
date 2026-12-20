<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { api, clearToken, getToken, setToken, type AuditEntry } from './api'
import TimetableView from './views/TimetableView.vue'
import AttendanceView from './views/AttendanceView.vue'
import GradeView from './views/GradeView.vue'
import AssetView from './views/AssetView.vue'

const token = ref(getToken())
const tab = ref<'timetable' | 'attendance' | 'grade' | 'asset' | 'audit'>('timetable')
const loginInput = ref('')
const error = ref('')
const audit = ref<AuditEntry[]>([])

const loggedIn = computed(() => token.value.length > 0)

function login() {
  if (!loginInput.value.trim()) {
    error.value = '请粘贴 drafftink-id 签发的 admin audience token'
    return
  }
  setToken(loginInput.value.trim())
  token.value = getToken()
  error.value = ''
}

function logout() {
  clearToken()
  token.value = ''
}

async function loadAudit() {
  try {
    audit.value = await api.audit()
  } catch (e) {
    error.value = (e as Error).message
  }
}

onMounted(() => {
  if (loggedIn.value) loadAudit()
})
</script>

<template>
  <div class="shell">
    <header>
      <h1>drafftink 行政控制面板</h1>
      <div v-if="loggedIn" class="user">
        <span>已登录</span>
        <button type="button" @click="logout">退出</button>
      </div>
    </header>

    <div v-if="!loggedIn" class="login">
      <h2>登录</h2>
      <p>本面板不保存密码。请从 drafftink-id 获取 <code>aud=admin</code> 的短 token 后粘贴至此。</p>
      <textarea v-model="loginInput" rows="4" placeholder="eyJ..."></textarea>
      <button type="button" @click="login">进入</button>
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
