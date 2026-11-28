# MotoStock

Logiciel de bureau Windows, hors ligne, pour la gestion d'un magasin de pièces détachées de motos.
Le cahier des charges complet est dans [SPEC.md](SPEC.md).

Technologies : Tauri 2 (Rust), SvelteKit + TypeScript + Tailwind CSS, SQLite (mode WAL).

## Avancement

Le développement suit l'ordre de la section 16.4 du cahier des charges.

| Étape | Contenu | État |
|---|---|---|
| 1 | Projet Tauri, base SQLite, migration 001, assistant de premier lancement | Fait |
| 2 | Connexion, profils, comptes, permissions | Fait |
| 3 | Taux de TVA et réglages | Fait |
| 4 | Catalogue de pièces, recherche, import CSV | Fait |
| 5 | Fournisseurs et achats | Fait |
| 6 | Ventes, remises, retours, facture PDF et ticket | Fait |
| 7 | Mouvements de stock, ajustements, inventaire, alertes | Fait |
| 8 | Rapports, exports | Fait |
| 9 | Sauvegardes, restauration, vérification d'intégrité | Fait |
| 10 | Installateur Windows | Fait |

## Documents

- [Guide d'installation](docs/guide-installation.md)
- [Manuel utilisateur](docs/manuel-utilisateur.md)
- [Exemple de catalogue à importer](docs/exemple-catalogue.csv) (jeu de données de test)
- [Cahier des charges](SPEC.md)

## Installateur

`npm run tauri build` produit `src-tauri\target\release\bundle\nsis\MotoStock_1.0.0_x64-setup.exe`
(environ 3 Mo). L'installation se fait pour l'utilisateur Windows courant, sans droits
d'administrateur. Le désinstalleur ne touche jamais à `C:\ProgramData\MotoStock`.

Test fait sur Windows 11 : installation, lancement, désinstallation, réinstallation, lancement.
Les fichiers de données sont restés identiques (empreintes SHA-256) et aucune base n'a été
créée dans le dossier d'installation. Le même test reste à faire à la main sur Windows 10.

## Emplacement des données

- Base de données : `C:\ProgramData\MotoStock\stock.db`
- Copies de sécurité : `C:\ProgramData\MotoStock\Backups\`

Ce dossier est créé au premier lancement, en dehors du dossier d'installation : les données
restent sur le PC après la désinstallation et sont réutilisées à la réinstallation.
À sa création, le dossier est ouvert en lecture et écriture au groupe Windows « Utilisateurs ».

Il n'existe **aucune table clients**. Le seul texte libre lié à une vente est `sales.buyer_label`.

## Prérequis pour développer

- Windows 10 ou 11 (64 bits)
- [Node.js](https://nodejs.org/) 20 ou plus récent
- [Rust](https://rustup.rs/) (toolchain `stable-x86_64-pc-windows-msvc`)
- Build Tools pour Visual Studio avec « Développement Desktop en C++ » **et le SDK Windows**
- WebView2 (déjà présent sur Windows 11)

## Commandes

```powershell
npm install               # dépendances de l'interface
npm run tauri dev         # lancer l'application en développement
npm run check             # vérification TypeScript / Svelte
cd src-tauri; cargo test  # tests Rust
npm run tauri build       # produire l'installateur (src-tauri\target\release\bundle\nsis\)
```

## Structure

```text
src/                      Interface SvelteKit (français)
  lib/api.ts              Appels aux commandes Rust (seul accès aux données)
  lib/stores/session.ts   Utilisateur connecté et permissions (affichage seulement)
  lib/api/                Appels par domaine (catalogue, achats, ventes, stock, rapports, sauvegardes)
  lib/components/         Modal, PartPicker, Pager, StockBadge, ExportButtons
  routes/                 setup, login, recovery, (app)/{dashboard,sales,parts,stock,purchases,
                          suppliers,reports,settings/…}
src-tauri/
  src/main.rs
  src/db/                 Connexion, migrations/001_init.sql
  src/auth/               Hachage Argon2, session, catalogue et vérification des permissions
  src/db/backup.rs        Sauvegardes, intégrité, restauration
  src/commands/           Commandes Tauri : setup, auth, users, profiles, activity, vat, settings,
                          store, catalog, parts, import, suppliers, purchases, sales, stock,
                          reports, backup
  src/services/           Calcul TVA, montants, PDF, facture, export CSV/Excel/PDF
  tauri.conf.json
```

## Base de données et migrations

- Le schéma initial est `src-tauri/src/db/migrations/001_init.sql` (section 15 du cahier des charges).
- La version du schéma est stockée dans la table `schema_version`.
- Au démarrage, les migrations en attente sont appliquées automatiquement, chacune dans une
  transaction. Avant de migrer une base existante, une copie est écrite dans
  `Backups\stock-avant-migration-v<N>-<date>.db`.
- Pour faire évoluer le schéma : ajouter un fichier `00N_*.sql` et une ligne dans
  `MIGRATIONS` (`src-tauri/src/db/migrations.rs`). Ne jamais modifier une migration déjà livrée.

## Sauvegarde et restauration

- **Automatique :** une copie par jour dans `C:\ProgramData\MotoStock\Backups\` (dossier modifiable),
  au premier lancement ou à la première connexion de la journée. Les 14 dernières sont gardées
  (réglable de 7 à 30).
- **Manuelle :** Paramètres > Sauvegardes > « Sauvegarder maintenant », ou vers une clé USB.
- **Restauration :** Paramètres > Sauvegardes > « Restaurer ». La base actuelle est d'abord copiée
  (fichier `stock-avant-restauration-…`), puis remplacée ; il faut ensuite se reconnecter.
- **Base endommagée :** l'intégrité est vérifiée à chaque démarrage. Si la base est illisible,
  l'application propose directement de restaurer une sauvegarde ; les fichiers abîmés sont mis de
  côté (`stock-endommagee-…`), jamais supprimés.
- **À la main, en dernier recours :** fermer MotoStock, remplacer `stock.db` par une sauvegarde
  renommée, et supprimer `stock.db-wal` et `stock.db-shm` s'ils existent.

## Choix faits sur les points ambigus

Conformément à la section 16.6, l'option la plus simple a été retenue à chaque fois.

1. **Montants en entiers.** Les prix et totaux sont stockés en `INTEGER`, dans la plus petite
   unité de la devise (centimes ou millimes), comme le demande la fin de la section 15.
   Les colonnes `REAL` du schéma de référence qui contiennent un montant sont donc des `INTEGER` ;
   les pourcentages restent des `REAL`.
2. **PRAGMA hors du fichier de migration.** `journal_mode = WAL` et `foreign_keys = ON` sont
   appliqués à chaque ouverture de connexion et non dans `001_init.sql`, car SQLite refuse de
   changer de mode de journal dans une transaction.
3. **Migrations.** Un petit moteur maison s'appuie sur la table `schema_version` exigée par le
   cahier des charges, plutôt que `rusqlite_migration` qui utilise `PRAGMA user_version`.
4. **Profils de départ.** Propriétaire, Vendeur et Magasinier sont insérés par la migration 001,
   une seule fois : un profil supprimé par le propriétaire n'est jamais recréé.
5. **Profil Propriétaire.** Il possède toutes les permissions par définition (`is_system = 1`),
   sans ligne dans `profile_permissions`. Une permission ajoutée plus tard lui est donc acquise
   automatiquement.
6. **Règles de saisie du compte.** Identifiant de 3 à 50 caractères, mot de passe d'au moins
   8 caractères. Le cahier des charges ne fixe pas de règle.
7. **Premier lancement.** L'assistant s'affiche tant qu'aucun compte n'existe. Les commandes
   `app_status` et `setup_owner` sont les seules utilisables sans session ; `setup_owner` est
   refusée dès qu'un compte existe.
8. **SvelteKit.** L'interface utilise SvelteKit en mode application statique (sans serveur),
   ce qui donne directement la structure `src/routes` et `src/lib` demandée. Avec SvelteKit 3,
   l'alias de `src/lib` s'écrit `#lib`.
9. **Icône.** L'icône actuelle (lettre M sur fond bleu) est provisoire.
10. **Permissions réservées au Propriétaire.** `users.manage` et `profiles.manage` ne peuvent être
    données à aucun autre profil (lecture de « de façon fixe », section 13.3). `settings.vat` peut
    être déléguée. Conséquence : seul un Propriétaire gère les comptes et les profils.
11. **Verrouillage.** Après 5 échecs de connexion consécutifs, le compte est verrouillé 15 minutes
    (le cahier des charges dit « temporaire » sans durée). Le propriétaire peut le lever en
    réinitialisant le mot de passe.
12. **Identifiants.** La casse est ignorée à la connexion et pour l'unicité (« Patron » = « patron »).
13. **Session.** Elle vit en mémoire côté Rust (un seul utilisateur connecté à la fois sur le poste)
    et disparaît à la fermeture de l'application. À chaque commande, le compte, son profil et ses
    permissions sont relus dans la base : un changement s'applique à l'action suivante.
14. **Désactiver ou supprimer un profil.** La désactivation exige de réaffecter les comptes
    *actifs* ; la suppression exige de réaffecter *tous* les comptes du profil, y compris
    désactivés, car chaque compte doit garder un profil.
15. **Journal d'activité.** Sa consultation demande `users.manage` (aucune permission dédiée dans
    la section 13.3). Le filtre par profil porte sur le profil actuel de l'utilisateur.
16. **Changement de son propre mot de passe.** Non prévu par le cahier des charges : seul un
    Propriétaire réinitialise les mots de passe (y compris le sien).
17. **Modifier le pourcentage d'un taux utilisé par des pièces.** Un récapitulatif indique le
    nombre de pièces touchées avant confirmation. Si « Appliquer ce changement aux pièces » est
    coché, le taux est modifié sur place et ces pièces passent au nouveau pourcentage. Sinon,
    l'ancien taux est conservé tel quel pour ces pièces et un nouveau taux est créé à côté.
    Dans les deux cas, les factures passées gardent le taux copié au moment de la vente.
18. **Suppression d'un taux.** « Jamais été utilisé » est vérifié par « aucune pièce n'y est
    rattachée ». Le taux par défaut ne peut être ni désactivé ni supprimé tant qu'un autre taux
    existe : il faut d'abord choisir un autre taux par défaut. Le premier taux créé devient le
    taux par défaut.
19. **Valeurs de départ des réglages.** Tant que le propriétaire n'a rien réglé : TVA activée,
    prix saisis TTC, devise « DT » à 3 décimales. Tout est modifiable dans Paramètres > TVA et
    réglages. Aucun taux de TVA n'existe au départ : le propriétaire crée les siens.
20. **Décimales de la devise.** Les montants étant stockés en entiers dans la plus petite unité,
    le nombre de décimales ne peut plus être changé dès qu'une pièce, une vente ou un achat existe.
21. **Changement HT / TTC.** Les prix déjà saisis ne sont pas recalculés : ils sont relus dans le
    nouveau sens. L'écran affiche un avertissement.
22. **Arrondi.** Au plus proche, le demi étant arrondi vers le haut, sur chaque ligne puis somme.
    La remise est arrondie de la même façon avant le calcul de la TVA.
23. **Permissions des réglages.** Lire les réglages demande seulement d'être connecté (ils
    servent à afficher les prix) ; les modifier, ainsi que tout l'écran des taux, demande
    `settings.vat`. Les informations du magasin (`settings.store`) viendront avec les factures.

24. **Stock et fiche de pièce.** La quantité ne se modifie jamais par la fiche. Le stock initial
    saisi à la création (ou importé) crée un mouvement de type `adjustment` avec le motif
    « Stock initial ». La permission `parts.edit` suffit pour ce stock initial.
25. **Prix et permissions.** Fixer ou changer un prix de vente demande `prices.sell.edit`, y
    compris à la création ; voir, fixer ou changer un prix d'achat demande `prices.purchase.view`.
    Sans ces permissions, une pièce est créée avec des prix à 0 (cas du Magasinier par défaut).
    Le prix d'achat est toujours hors taxes.
26. **État du stock.** Rupture : quantité à 0 ou moins. Faible : quantité égale ou inférieure au
    seuil minimum. Normal : au-dessus du seuil.
27. **Désactiver une pièce.** `parts.delete` désactive ou réactive ; aucune suppression
    définitive n'est proposée, pour garder l'historique.
28. **Catégories et marques.** Elles se créent en les tapant dans la fiche d'une pièce, et se
    renomment ou se suppriment (si inutilisées) dans Paramètres, avec `parts.edit`.
29. **Import du catalogue.** Fichiers CSV (séparateur `;`, `,` ou tabulation, UTF-8 ou
    Windows-1252) et Excel (première feuille). La première ligne contient les titres de colonnes ;
    « référence » et « désignation » sont obligatoires. Une vérification sans enregistrement
    précède l'import. Les références déjà présentes sont ignorées, les lignes invalides sont
    listées. La colonne TVA contient un pourcentage qui doit correspondre à un taux actif ; vide,
    le taux par défaut s'applique. Un exemple est fourni : `docs/exemple-catalogue.csv`.
30. **Recherche.** Chaque mot saisi doit se retrouver dans la référence, la désignation, la
    marque, les modèles compatibles ou le code-barres. Résultats par pages de 50.

31. **Annulation d'un achat.** Le schéma de référence n'ayant pas d'état pour les achats, la
    migration 002 ajoute `purchases.status` (`valid` ou `cancelled`). L'annulation est réservée
    au profil Propriétaire, retire le stock reçu par un mouvement négatif de type `purchase`, est
    écrite dans le journal, et est refusée si une partie du stock a déjà été vendue (le stock ne
    devient jamais négatif). Les prix d'achat mis à jour par l'achat ne sont pas rétablis.
32. **Achats.** Les prix d'achat sont hors taxes. La date du bon d'achat est une date sans heure,
    pas dans le futur. `suppliers.manage` gère les fournisseurs ; `purchases.manage` crée les
    achats ; chacune des deux permet de consulter fournisseurs et historique des achats.
33. **Fournisseurs.** Un fournisseur se désactive (il garde son historique) mais ne se supprime pas.

34. **Prix de vente.** Une vente utilise toujours le prix de la fiche ; le vendeur ne peut pas
    saisir un autre prix. La seule réduction possible est la remise en pourcentage, appliquée à
    toute la vente, dans la limite du profil.
35. **Stock et ventes.** Une vente n'est jamais acceptée au-delà du stock disponible, quel que
    soit le profil : le stock ne devient négatif que par un ajustement manuel avec motif.
36. **Lignes de vente.** La migration 003 ajoute `sale_items.total_ht` (total hors taxes de la
    ligne, remise déduite). `unit_price_ht` est le prix unitaire hors taxes avant remise.
37. **Numéro de facture.** Préfixe et nombre de chiffres réglables (par défaut `FAC-000001`). Le
    compteur avance dans la transaction de la vente : une vente refusée ne consomme pas de numéro.
    Une vente annulée garde le sien.
38. **Retours.** Un retour remet la pièce en stock (mouvement `return`) et est limité à la
    quantité vendue. Il ne modifie pas la facture d'origine ; les rapports le déduisent.
39. **Annulation d'une vente.** Avec `sales.cancel` : les pièces non encore retournées
    reviennent en stock (mouvement `sale` positif), la vente passe à l'état `cancelled`.
40. **Facture PDF et ticket.** « Enregistrer la facture en PDF » produit un fichier PDF A4 généré
    par le logiciel (sans le logo). « Imprimer la facture » et « Imprimer le ticket » (80 mm)
    passent par l'impression Windows, avec le logo sur la facture.
41. **Détail de TVA.** Une facture affiche le détail par taux si elle a été émise avec de la TVA
    ou si le magasin est assujetti ; sinon elle porte « TVA non applicable ».
42. **Historique des ventes.** Visible avec l'une des permissions `sales.create`, `sales.return`,
    `sales.cancel` ou `reports.view`. Les prix d'achat n'y figurent jamais.

43. **Ajustement manuel.** Avec `stock.adjust` : ajout ou retrait d'une quantité, motif
    obligatoire, tracé dans les mouvements et le journal d'activité. C'est la seule opération qui
    peut rendre un stock négatif.
44. **Inventaire.** Avec `stock.inventory` : on compose une feuille (pièce par pièce, par
    catégorie ou tout le catalogue), on saisit les quantités comptées, l'écran calcule les écarts,
    et la validation corrige chaque écart par un mouvement `adjustment` dont le motif indique le
    compté et l'attendu. La feuille n'est pas enregistrée tant qu'elle n'est pas validée
    (pas de table d'inventaire dans le schéma).
45. **Alertes de stock.** Le tableau de bord affiche les pièces en rupture et en stock faible,
    avec un lien vers le catalogue filtré. La liste de réapprovisionnement détaillée est dans
    les rapports.
46. **Tableau de bord.** Chaque chiffre n'est renvoyé que si le profil y a droit : alertes avec
    `parts.view`, ventes du jour avec `reports.view`, valeur du stock avec `reports.financial`.
    La valeur du stock ne compte que les pièces actives en quantité positive.
47. **Journal des mouvements.** Lisible avec `parts.view`, filtrable par pièce, type et période.

48. **Chiffres des rapports.** Les ventes annulées sont exclues et les retours déduits : une ligne
    partiellement retournée est comptée au prorata des pièces gardées, dans la période de la
    vente d'origine. Les marges sont hors TVA et utilisent le prix d'achat copié au moment de la
    vente. Les périodes sont des jours en heure locale ; la semaine commence le lundi.
49. **Rapports et permissions.** `reports.view` donne les ventes par période, les pièces vendues
    et les pièces dormantes ; `reports.financial` ajoute les colonnes de marge et de valeur. La
    liste de réapprovisionnement est aussi visible avec `parts.view`.
50. **Pièces dormantes.** Pièces actives en stock sans vente depuis N jours (90 par défaut),
    jamais vendues en premier.
51. **Réapprovisionnement.** Pièces actives au seuil minimum ou en dessous ; « à commander au
    moins » est la quantité qui fait repasser le stock au-dessus du seuil.
52. **Exports.** Avec `data.export`, chaque tableau de rapport s'exporte en CSV (point-virgule,
    virgule décimale, lisible par Excel), en Excel (vrais nombres) et en PDF. Le fichier contient
    exactement ce qui est affiché à l'écran.
53. **Tests et Argon2.** Dans les tests seulement, Argon2id tourne avec un coût minimal pour ne
    pas fausser les mesures de performance. L'application utilise les paramètres par défaut
    (19 Mio de mémoire, 2 passes).

54. **Sauvegarde quotidienne.** Elle est faite au démarrage et à chaque connexion, si la copie du
    jour n'existe pas encore (pas de minuterie en arrière-plan). La rotation ne supprime que les
    copies automatiques ; les copies manuelles, d'avant migration et d'avant restauration sont
    gardées.
55. **Restauration.** Réservée à `backup.manage`. Le fichier choisi est vérifié (base SQLite
    saine, schéma MotoStock, version connue) avant toute modification. Une sauvegarde plus
    ancienne est migrée à l'ouverture. La restauration ferme la session.
56. **Base illisible au démarrage.** Personne ne pouvant se connecter, la liste des sauvegardes
    du dossier par défaut et la restauration sont alors accessibles sans session ; ces deux
    commandes sont refusées dès que la base fonctionne.
57. **Cache SQLite.** 32 Mo de cache par connexion, pour que la recherche sur un gros catalogue
    ne dépende pas du disque.

58. **Installateur.** NSIS en français, installation par utilisateur Windows (pas de droits
    d'administrateur). Les données restant dans `C:\ProgramData\MotoStock`, plusieurs utilisateurs
    Windows du même poste partagent la même base s'ils installent chacun le programme.
59. **Désinstallation.** Le désinstalleur de Tauri ne connaît pas `C:\ProgramData\MotoStock` : il
    ne le supprime pas et ne propose pas de le faire. Pour effacer les données, il faut supprimer
    ce dossier à la main.
60. **WebView2.** S'il manque sur un Windows 10, l'installateur le télécharge (seul moment où
    Internet peut être nécessaire). L'embarquer ferait dépasser la limite de 15 Mo.
61. **Mémoire.** Le programme lui-même utilise environ 30 à 40 Mo. Les processus WebView2
    (moteur d'affichage fourni par Windows) en utilisent davantage : la cible de 150 Mo du cahier
    des charges n'est tenue que pour le programme seul.
62. **Manuel.** Le manuel et le guide d'installation sont livrés en Markdown, pas en PDF.
