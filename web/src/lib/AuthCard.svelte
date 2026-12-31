<script lang="ts">
  import type { Snippet } from 'svelte';
  import { brand } from './brand.svelte';
  import Logo from './Logo.svelte';

  let { title, lead, children }: { title: string; lead: string; children: Snippet } = $props();
</script>

<main class="page">
  <section class="card auth" aria-labelledby="auth-title">
    <div class="brand">
      <Logo size={40} />
      <span>{brand.name}</span>
    </div>
    <h1 id="auth-title">{title}</h1>
    <p class="lead">{lead}</p>
    {@render children()}
  </section>
</main>

<style>
  .page {
    min-height: 100vh;
    display: grid;
    place-items: center;
    padding: 24px 16px;
  }
  .auth {
    width: 100%;
    max-width: 420px;
    padding: 32px 28px;
    display: grid;
    gap: 14px;
    animation: rise 0.35s ease-out;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    font-weight: 700;
    font-size: 1.1rem;
    letter-spacing: 0.01em;
    margin-bottom: 6px;
  }
  h1 {
    font-size: 1.45rem;
  }
  .lead {
    color: var(--muted);
    margin-bottom: 6px;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }
</style>
