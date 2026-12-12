<script setup lang="ts">
import { ref } from 'vue'
import { api, type AssetRecord } from '../api'

const assets = ref<AssetRecord[]>([])
const error = ref('')
const draft = ref({ name: '', category: '设备', location: '', custodianId: '' })

async function load() {
  error.value = ''
  try {
    assets.value = await api.assets.list()
  } catch (e) {
    error.value = (e as Error).message
  }
}

async function save() {
  error.value = ''
  try {
    await api.assets.put({
      assetId: '',
      schoolId: 'school-1',
      name: draft.value.name,
      category: draft.value.category,
      location: draft.value.location,
      custodianId: draft.value.custodianId,
      checkedAt: null,
    })
    draft.value = { name: '', category: '设备', location: '', custodianId: '' }
    await load()
  } catch (e) {
    error.value = (e as Error).message
  }
}
</script>

<template>
  <section>
    <h2>资产台账</h2>
    <div class="bar"><button type="button" @click="load">加载</button></div>
    <p v-if="error" class="error">{{ error }}</p>
    <table>
      <thead><tr><th>名称</th><th>类别</th><th>位置</th><th>保管人</th></tr></thead>
      <tbody>
        <tr v-for="a in assets" :key="a.assetId">
          <td>{{ a.name }}</td><td>{{ a.category }}</td><td>{{ a.location }}</td><td>{{ a.custodianId }}</td>
        </tr>
        <tr v-if="!assets.length"><td colspan="4" class="empty">暂无资产</td></tr>
      </tbody>
    </table>
    <div class="bar">
      <label>名称 <input v-model="draft.name" /></label>
      <label>类别 <input v-model="draft.category" /></label>
      <label>位置 <input v-model="draft.location" /></label>
      <label>保管人 ID <input v-model="draft.custodianId" /></label>
      <button type="button" @click="save">新增</button>
    </div>
  </section>
</template>
