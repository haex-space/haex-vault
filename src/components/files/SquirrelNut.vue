<script setup lang="ts">
/**
 * haex-vault's squirrel gnawing at an acorn: the sign that something is on its way, shown by the loader
 * of the file lists and by the transfer of a link (spec 106). The size comes from the caller's class
 * (`size-20`), this component only clips the strip to one frame.
 *
 * The animation is a sprite of four frames side by side (`assets/loader/squirrel-nut.webp`, made
 * from the app icon with an image model), stepped through like a flip book. With reduced motion it
 * stays on its first frame and only fades slowly in and out.
 */
import sprite from '~/assets/loader/squirrel-nut.webp'
</script>

<template>
  <div class="overflow-hidden">
    <img
      :src="sprite"
      alt=""
      class="gnaw h-full w-[400%] max-w-none"
      draggable="false"
    />
  </div>
</template>

<style scoped>
/* Four frames, about six a second: each step moves the strip by one frame. */
.gnaw {
  animation: gnaw 660ms steps(4) infinite;
}

@keyframes gnaw {
  to {
    transform: translateX(-100%);
  }
}

/* Without motion the squirrel stays on its first frame and only fades in and out. */
@keyframes breathe {
  50% {
    opacity: 0.5;
  }
}

@media (prefers-reduced-motion: reduce) {
  .gnaw {
    animation: breathe 1.6s ease-in-out infinite;
  }
}
</style>
