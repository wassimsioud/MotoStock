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

  /** Une entrée de menu s'affiche si le profil a l'une des permissions listées. */
  const menu: { title: string; links: { href: string; label: string; any: string[] }[] }[] = [
    {
      title: '',
      links: [
        { href: '/dashboard', label: 'Tableau de bord', any: [] },
        { href: '/sales/new', label: 'Nouvelle vente', any: ['sales.create'] },
        { href: '/sales', label: 'Historique des ventes', any: ['sales.create', 'sales.return', 'sales.cancel', 'reports.view'] },
        { href: '/parts', label: 'Catalogue', any: ['parts.view'] },
        { href: '/stock', label: 'Mouvements de stock', any: ['parts.view'] },
        { href: '/stock/inventory', label: 'Inventaire', any: ['stock.inventory'] },
        { href: '/purchases', label: 'Achats', any: ['purchases.manage', 'suppliers.manage'] },
        { href: '/suppliers', label: 'Fournisseurs', any: ['suppliers.manage', 'purchases.manage'] },
        { href: '/reports', label: 'Rapports', any: ['reports.view', 'parts.view'] }
      ]
    },
    {
      title: 'Paramètres',
      links: [
        { href: '/settings/store', label: 'Magasin et factures', any: ['settings.store'] },
        { href: '/settings/catalog', label: 'Catégories et marques', any: ['parts.edit'] },
        { href: '/settings/vat', label: 'TVA et réglages', any: ['settings.vat'] },
        { href: '/settings/backup', label: 'Sauvegardes', any: ['backup.manage'] },
        { href: '/settings/users', label: 'Utilisateurs', any: ['users.manage'] },
        { href: '/settings/profiles', label: 'Profils et permissions', any: ['profiles.manage'] },
        { href: '/settings/activity', label: "Journal d'activité", any: ['users.manage'] }
      ]
    }
  ];

  const visibleMenu = $derived(
    menu
      .map((group) => ({
        ...group,
        links: group.links.filter((l) => l.any.length === 0 || l.any.some((p) => can($session, p)))
      }))
      .filter((group) => group.links.length > 0)
  );

  /** Lien du menu correspondant à la page affichée (le chemin le plus précis). */
  const activeHref = $derived(
    visibleMenu
      .flatMap((group) => group.links.map((link) => link.href))
      .filter((href) => page.url.pathname === href || page.url.pathname.startsWith(href + '/'))
      .sort((a, b) => b.length - a.length)[0] ?? ''
  );
</script>

{#if ready && $session}
  <div class="flex h-screen print:block print:h-auto">
    <aside class="flex w-60 shrink-0 flex-col overflow-y-auto bg-slate-900 text-slate-200 print:hidden">
      <div class="px-5 py-4 text-xl font-bold text-white">MotoStock</div>
      <nav class="flex-1 px-3">
        {#each visibleMenu as group (group.title)}
          {#if group.title}
            <div class="mt-4 px-3 pb-1 text-xs font-semibold tracking-wide text-slate-500 uppercase">
              {group.title}
            </div>
          {/if}
          {#each group.links as link (link.href)}
            <a
              href={link.href}
              class="mb-1 block rounded-md px-3 py-2 text-sm hover:bg-slate-800 {link.href === activeHref
                ? 'bg-slate-800 font-semibold text-white'
                : ''}"
            >
              {link.label}
            </a>
          {/each}
        {/each}
      </nav>
      <div class="border-t border-slate-700 p-4 text-sm">
        <div class="font-semibold text-white">{$session.username}</div>
        <div class="text-slate-400">{$session.profileName}</div>
        <button class="btn mt-3 w-full" type="button" onclick={signOut}>Se déconnecter</button>
      </div>
    </aside>
    <main class="flex-1 overflow-y-auto p-8 print:overflow-visible print:p-0">
      {@render children()}
    </main>
  </div>
{:else}
  <main class="flex h-screen items-center justify-center text-slate-500">Chargement…</main>
{/if}
