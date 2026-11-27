<script lang="ts">
  import { afterNavigate, goto } from '$app/navigation';
  import { page } from '$app/state';
  import { currentSession, logout } from '#lib/api.ts';
  import { can, session } from '#lib/stores/session.ts';

  let { children } = $props();
  let ready = $state(false);

  // Toutes les pages de l'application exigent une session. Elle est relue à
  // chaque changement de page : un changement de profil ou de permissions se
  // voit donc tout de suite dans les menus.
  afterNavigate(async () => {
    try {
      const user = await currentSession();
      session.set(user);
      ready = !!user;
      if (!user) await goto('/login', { replace: true });
    } catch {
      session.set(null);
      ready = false;
      await goto('/', { replace: true });
    }
  });

  async function signOut() {
    await logout();
    session.set(null);
    await goto('/login', { replace: true });
  }

  const links = $derived(
    [
      { href: '/dashboard', label: 'Tableau de bord', show: true },
      { href: '/settings/vat', label: 'TVA et réglages', show: can($session, 'settings.vat') },
      { href: '/settings/users', label: 'Utilisateurs', show: can($session, 'users.manage') },
      { href: '/settings/profiles', label: 'Profils et permissions', show: can($session, 'profiles.manage') },
      { href: '/settings/activity', label: "Journal d'activité", show: can($session, 'users.manage') }
    ].filter((link) => link.show)
  );
</script>

{#if ready && $session}
  <div class="flex h-screen">
    <aside class="flex w-60 shrink-0 flex-col bg-slate-900 text-slate-200">
      <div class="px-5 py-4 text-xl font-bold text-white">MotoStock</div>
      <nav class="flex-1 space-y-1 px-3">
        {#each links as link (link.href)}
          <a
            href={link.href}
            class="block rounded-md px-3 py-2 text-sm hover:bg-slate-800 {page.url.pathname.startsWith(link.href)
              ? 'bg-slate-800 font-semibold text-white'
              : ''}"
          >
            {link.label}
          </a>
        {/each}
      </nav>
      <div class="border-t border-slate-700 p-4 text-sm">
        <div class="font-semibold text-white">{$session.username}</div>
        <div class="text-slate-400">{$session.profileName}</div>
        <button class="btn mt-3 w-full" type="button" onclick={signOut}>Se déconnecter</button>
      </div>
    </aside>
    <main class="flex-1 overflow-y-auto p-8">
      {@render children()}
    </main>
  </div>
{:else}
  <main class="flex h-screen items-center justify-center text-slate-500">Chargement…</main>
{/if}
