# Sync watchers on the same source run in reverse order of definition

Labels:

## Description

Watchers created with `{ flush: 'sync' }` that watch the same source should run their callbacks in the order they were defined, like non-sync watchers do. On the current 3.5 branch they run last-in, first-out:

```ts
import { ref, computed, watch } from 'vue'

const n = ref(0)
const compN = computed(() => n.value)

for (let i = 0; i < 3; i++) {
  watch(n, v => console.log(`n (${i})`, v), { flush: 'sync' })
}
n.value++
// actual:   n (2) 1, n (1) 1, n (0) 1
// expected: n (0) 1, n (1) 1, n (2) 1
```

The same happens when the sync watchers observe a `computed` (`watch(compN, ...)`). In 3.4 the ref case was in order but the computed case moved the first watcher to the end; in 3.5 both are reversed. Users rely on the definition order, for example when one sync watcher sets up state that the next one reads.

Reported in the Vue issue "Inconsistent execution order of Sync Watchers on `computed` property".

## Acceptance criteria

- Several `flush: 'sync'` watchers on the same ref run, after one change, in the order in which they were created.
- The same holds for sync watchers on a `computed` derived from that ref.
- Sync watcher callbacks still run synchronously, before the assignment that triggered them returns.
- Existing behaviour of effects, computed values and pre/post watchers does not change.
