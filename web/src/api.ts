/** 行政域 API 客户端。登录态由 HttpOnly cookie 维持，浏览器脚本不接触 token。 */

export class ApiError extends Error {
  constructor(
    public code: string,
    message: string,
    public status: number,
  ) {
    super(message)
  }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const headers = new Headers(init?.headers)
  if (init?.body) headers.set('Content-Type', 'application/json')
  const response = await fetch(`/api/admin${path}`, {
    ...init,
    headers,
    credentials: 'include',
  })
  if (!response.ok) {
    let code = 'E_ADMIN_INTERNAL'
    let message = `请求失败（${response.status}）`
    try {
      const body = await response.json()
      code = body?.error?.code ?? code
      message = body?.error?.message ?? message
    } catch {
      // 非 JSON 错误体，保留默认消息
    }
    throw new ApiError(code, message, response.status)
  }
  return (await response.json()) as T
}

export interface TimetableEntry {
  entryId: string
  schoolId: string
  classId: string
  subjectId: string
  teacherId: string
  weekday: number
  periodIndex: number
  room: string | null
  version: number
}

export interface AttendanceRecord {
  recordId: string
  schoolId: string
  classId: string
  studentId: string
  day: string
  periodIndex: number
  status: string
  markedBy: string
  markedAt: string
}

export interface GradeRecord {
  recordId: string
  schoolId: string
  classId: string
  subjectId: string
  studentId: string
  examName: string
  score: number
  maxScore: number
  enteredBy: string
  enteredAt: string
  comment: string | null
}

export interface AssetRecord {
  assetId: string
  schoolId: string
  name: string
  category: string
  location: string
  custodianId: string
  checkedAt: string | null
}

export interface AuditEntry {
  auditId: string
  schoolId: string
  actorId: string
  action: string
  targetId: string
  occurredAt: string
  beforeJson: string | null
  afterJson: string | null
}

export interface ReviewApproval {
  operationId: string
  schoolId: string
  operation: string
  targetId: string
  proposerId: string
  approverId: string | null
  state: 'proposed' | 'approved' | 'rejected'
  createdAt: string
}

export const api = {
  login: (username: string, password: string) =>
    request<{ username: string; expiresIn: number }>('/login', {
      method: 'POST',
      body: JSON.stringify({ username, password }),
    }),
  logout: () =>
    fetch('/api/admin/logout', { method: 'POST', credentials: 'include' }),
  session: () => request<{ actorId: string }>('/session'),
  timetable: {
    list: (schoolId: string, classId?: string) =>
      request<TimetableEntry[]>(`/timetable?schoolId=${encodeURIComponent(schoolId)}${classId ? `&classId=${encodeURIComponent(classId)}` : ''}`),
    put: (entry: TimetableEntry) =>
      request<TimetableEntry>('/timetable', { method: 'POST', body: JSON.stringify(entry) }),
  },
  attendance: {
    list: (schoolId: string, classId: string, day: string) =>
      request<AttendanceRecord[]>(`/attendance?schoolId=${encodeURIComponent(schoolId)}&classId=${encodeURIComponent(classId)}&day=${encodeURIComponent(day)}`),
    mark: (req: { schoolId: string; classId: string; studentId: string; day: string; periodIndex: number; status: string }) =>
      request<AttendanceRecord>('/attendance', { method: 'POST', body: JSON.stringify(req) }),
  },
  grades: {
    list: (schoolId: string, classId: string, subjectId?: string) =>
      request<GradeRecord[]>(`/grades?schoolId=${encodeURIComponent(schoolId)}&classId=${encodeURIComponent(classId)}${subjectId ? `&subjectId=${encodeURIComponent(subjectId)}` : ''}`),
    put: (record: GradeRecord) =>
      request<GradeRecord>('/grades', { method: 'POST', body: JSON.stringify(record) }),
    publish: (targetId: string) =>
      request<ReviewApproval>('/grades/publish', { method: 'POST', body: JSON.stringify({ targetId }) }),
  },
  approve: (operationId: string) =>
    request<ReviewApproval>('/reviews/approve', { method: 'POST', body: JSON.stringify({ operationId }) }),
  reject: (operationId: string) =>
    request<ReviewApproval>('/reviews/reject', { method: 'POST', body: JSON.stringify({ operationId }) }),
  assets: {
    list: () => request<AssetRecord[]>('/assets'),
    put: (record: AssetRecord) =>
      request<AssetRecord>('/assets', { method: 'POST', body: JSON.stringify(record) }),
  },
  audit: () => request<AuditEntry[]>('/audit'),
}
