<script lang="ts">
  import { afterNavigate, goto } from '$app/navigation';
  import { page } from '$app/state';
  import { currentSession, logout } from '#lib/api.ts';
  import { can, session } from '#lib/stores/session.ts';
  import { refreshSettings } from '#lib/stores/settings.ts';

  let { children } = $props();
  let ready = $state(false);

  // Toutes les pages de l'application exigent une session. Elle est relue à
  // chaque changement de page : un changement de profil ou de permissions se
  // voit donc tout de suite dans les menus.
  afterNavigate(async () => {
    try {
      const user = await currentSession();
      session.set(user);
      if (!user) {
        ready = false;
        await goto('/login', { replace: true });
        return;
      }
      await refreshSettings();
      ready = true;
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

  type Link = { href: string; label: string; icon: string; any: string[] };

  /** Icônes (tracés SVG, style « contour »). */
  const icons: Record<string, string> = {
    home: 'M3 10.5 12 3l9 7.5V20a1 1 0 0 1-1 1h-5v-6h-6v6H4a1 1 0 0 1-1-1z',
    cart: 'M3 4h2l2.4 11.2a1 1 0 0 0 1 .8h9.2a1 1 0 0 0 1-.8L20 8H6.2M9 20a1 1 0 1 0 0 .01M18 20a1 1 0 1 0 0 .01',
    receipt: 'M6 3h12v18l-3-2-3 2-3-2-3 2zM9 8h6M9 12h6',
    box: 'M21 8 12 3 3 8v8l9 5 9-5zM3 8l9 5 9-5M12 13v8',
    arrows: 'M7 4v16M7 4 3 8M7 4l4 4M17 20V4M17 20l-4-4M17 20l4-4',
    clipboard: 'M9 4h6v3H9zM7 5H5v16h14V5h-2M9 12l2 2 4-4',
    truck: 'M3 6h11v10H3zM14 10h4l3 3v3h-7M7 19a2 2 0 1 0 0-.01M17 19a2 2 0 1 0 0-.01',
    users: 'M16 20v-1a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v1M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8M22 20v-1a4 4 0 0 0-3-3.9M16 3.1a4 4 0 0 1 0 7.8',
    chart: 'M4 20V10M10 20V4M16 20v-7M22 20H2',
    gear: 'M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z',
    logout: 'M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4M10 17l5-5-5-5M15 12H3'
  };

  /** Une entrée de menu s'affiche si le profil a l'une des permissions listées. */
  const mainLinks: Link[] = [
    { href: '/dashboard', label: 'Tableau de bord', icon: 'home', any: [] },
    { href: '/sales/new', label: 'Nouvelle vente', icon: 'cart', any: ['sales.create'] },
    { href: '/sales/open', label: 'Factures ouvertes', icon: 'receipt', any: ['sales.create'] },
    { href: '/sales', label: 'Ventes', icon: 'receipt', any: ['sales.create', 'sales.return', 'sales.cancel', 'reports.view'] },
    { href: '/parts', label: 'Pièces', icon: 'box', any: ['parts.view'] },
    { href: '/stock', label: 'Mouvements de stock', icon: 'arrows', any: ['parts.view'] },
    { href: '/stock/inventory', label: 'Inventaire', icon: 'clipboard', any: ['stock.inventory'] },
    { href: '/purchases', label: 'Achats', icon: 'truck', any: ['purchases.manage', 'suppliers.manage'] },
    { href: '/suppliers', label: 'Fournisseurs', icon: 'users', any: ['suppliers.manage', 'purchases.manage'] },
    { href: '/reports', label: 'Rapports', icon: 'chart', any: ['reports.view', 'parts.view'] }
  ];

  /** Paramètres : cachés, affichés par le bouton engrenage. */
  const settingsLinks: Link[] = [
    { href: '/settings/store', label: 'Magasin et factures', icon: '', any: ['settings.store'] },
    { href: '/settings/catalog', label: 'Catégories et marques', icon: '', any: ['parts.edit'] },
    { href: '/settings/vat', label: 'TVA et devise', icon: '', any: ['settings.vat'] },
    { href: '/settings/backup', label: 'Sauvegardes', icon: '', any: ['backup.manage'] },
    { href: '/settings/users', label: 'Utilisateurs', icon: '', any: ['users.manage'] },
    { href: '/settings/profiles', label: 'Profils et permissions', icon: '', any: ['profiles.manage'] },
    { href: '/settings/activity', label: "Journal d'activité", icon: '', any: ['users.manage'] }
  ];

  const allowed = (links: Link[]) =>
    links.filter((l) => l.any.length === 0 || l.any.some((p) => can($session, p)));
  const visibleMain = $derived(allowed(mainLinks));
  const visibleSettings = $derived(allowed(settingsLinks));

  /** Lien du menu correspondant à la page affichée (le chemin le plus précis). */
  const activeHref = $derived(
    [...visibleMain, ...visibleSettings]
      .map((link) => link.href)
      .filter((href) => page.url.pathname === href || page.url.pathname.startsWith(href + '/'))
      .sort((a, b) => b.length - a.length)[0] ?? ''
  );
  const onSettingsPage = $derived(page.url.pathname.startsWith('/settings'));

  let settingsOpen = $state(false);
  afterNavigate(() => (settingsOpen = false));
</script>

{#snippet icon(name: string)}
  <svg class="size-5 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d={icons[name]} />
  </svg>
{/snippet}

<svelte:window onkeydown={(e) => e.key === 'Escape' && (settingsOpen = false)} />

{#if ready && $session}
  <div class="flex h-screen print:block print:h-auto">
    <aside class="flex w-64 shrink-0 flex-col border-r border-slate-200 bg-white print:hidden">
      <div class="flex items-center gap-2.5 px-5 py-5">
        <div class="flex size-9 items-center justify-center rounded-xl bg-indigo-600 text-lg font-bold text-white">M</div>
        <div class="text-lg font-semibold tracking-tight text-slate-900">MotoStock</div>
      </div>

      <nav class="flex-1 space-y-0.5 overflow-y-auto px-3">
        {#each visibleMain as link (link.href)}
          <a
            href={link.href}
            class="flex items-center gap-3 rounded-lg px-3 py-2 text-sm font-medium transition {link.href === activeHref
              ? 'bg-indigo-50 text-indigo-700'
              : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'}"
          >
            {@render icon(link.icon)}
            {link.label}
          </a>
        {/each}
      </nav>

      <div class="relative border-t border-slate-200 p-3">
        {#if settingsOpen}
          <!-- Clic en dehors : ferme le menu des paramètres. -->
          <button class="fixed inset-0 z-40 cursor-default" type="button" aria-label="Fermer" onclick={() => (settingsOpen = false)}></button>
          <div class="absolute bottom-full left-3 z-50 mb-2 w-60 rounded-xl border border-slate-200 bg-white p-1.5 shadow-lg">
            <div class="px-3 pt-1.5 pb-1 text-xs font-semibold tracking-wide text-slate-400 uppercase">Paramètres</div>
            {#each visibleSettings as link (link.href)}
              <a
                href={link.href}
                class="block rounded-lg px-3 py-2 text-sm transition {link.href === activeHref
                  ? 'bg-indigo-50 font-medium text-indigo-700'
                  : 'text-slate-700 hover:bg-slate-100'}"
              >
                {link.label}
              </a>
            {/each}
          </div>
        {/if}

        <div class="flex items-center gap-2">
          <div class="flex size-9 shrink-0 items-center justify-center rounded-full bg-slate-100 text-sm font-semibold text-slate-600 uppercase">
            {$session.username.slice(0, 1)}
          </div>
          <div class="min-w-0 flex-1">
            <div class="truncate text-sm font-semibold text-slate-900">{$session.username}</div>
            <div class="truncate text-xs text-slate-500">{$session.profileName}</div>
          </div>
          {#if visibleSettings.length > 0}
            <button
              class="rounded-lg p-2 transition hover:bg-slate-100 {settingsOpen || onSettingsPage ? 'text-indigo-600' : 'text-slate-500'}"
              type="button"
              title="Paramètres"
              aria-label="Paramètres"
              aria-expanded={settingsOpen}
              onclick={() => (settingsOpen = !settingsOpen)}
            >
              {@render icon('gear')}
            </button>
          {/if}
          <button class="rounded-lg p-2 text-slate-500 transition hover:bg-slate-100 hover:text-red-600" type="button" title="Se déconnecter" aria-label="Se déconnecter" onclick={signOut}>
            {@render icon('logout')}
          </button>
        </div>
      </div>
    </aside>
    <main class="flex-1 overflow-y-auto px-10 py-8 print:overflow-visible print:p-0">
      {@render children()}
    </main>
  </div>
{:else}
  <main class="flex h-screen items-center justify-center text-slate-500">Chargement…</main>
{/if}
