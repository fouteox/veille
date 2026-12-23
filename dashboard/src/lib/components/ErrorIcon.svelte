<!-- An octagon for an error, a triangle for a warning: the shape is enough, without the color. Lucide has no filled icon. -->
<svg class="lucide" viewBox="0 0 24 24" aria-hidden="true">
  <path d="M8 2h8l6 6v8l-6 6H8l-6-6V8Z" />
  <path class="mark" d="M12 7v5.5m0 4v.1" />
</svg>

<style>
  path {
    fill: currentColor;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .mark {
    stroke: var(--page);
    stroke-width: 2.6;
  }
</style>
