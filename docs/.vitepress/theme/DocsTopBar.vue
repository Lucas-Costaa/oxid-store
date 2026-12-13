<script setup lang="ts">
import { computed } from 'vue'
import { useData } from 'vitepress'

const { lang } = useData()
const en = computed(() => lang.value.startsWith('en'))
</script>

<template>
  <div class="docs-topbar" role="note">
    <span class="docs-topbar__label">{{ en ? 'DOCUMENTATION' : 'DOCUMENTAÇÃO' }}</span>
    <span class="docs-topbar__text">
      {{ en ? 'You are reading the OxidStore docs' : 'Você está na documentação do OxidStore' }}
    </span>
    <a
      class="docs-topbar__link"
      :href="en ? 'https://oxidstore.com.br/en/' : 'https://oxidstore.com.br'"
    >{{ en ? 'Go to oxidstore.com.br' : 'Ir para oxidstore.com.br' }} &rarr;</a>
  </div>
</template>
