<script lang="ts">
  import { session } from '#lib/stores/session.ts';
</script>

<!-- Étape 2 : page d'accueil. Les ventes du jour, alertes et valeur du stock arrivent avec les étapes suivantes. -->
<h1 class="text-2xl font-bold">Tableau de bord</h1>

<div class="card mt-6 max-w-2xl p-6">
  <p>
    Bonjour <strong>{$session?.username}</strong>, vous êtes connecté avec le profil
    <strong>{$session?.profileName}</strong>.
  </p>
  <p class="mt-3 text-sm text-slate-600">
    Les modules catalogue, ventes, achats, stock et rapports seront ajoutés aux étapes suivantes.
  </p>
</div>
