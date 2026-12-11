# MotoStock — Manuel utilisateur

MotoStock gère le stock, les achats et les ventes d'un magasin de pièces de moto. Il fonctionne
sans Internet, sur un seul PC.

Le menu de gauche n'affiche que ce que votre profil a le droit de faire. Si une entrée décrite ici
n'apparaît pas chez vous, demandez au propriétaire.

## 1. Se connecter

Saisissez votre identifiant et votre mot de passe. Après 5 mots de passe faux de suite, le compte
est verrouillé 15 minutes ; le propriétaire peut le débloquer en réinitialisant le mot de passe.

Pour quitter votre session, cliquez sur **Se déconnecter** en bas du menu.

## 2. Vendre

**Menu : Nouvelle vente**

1. Tapez quelques lettres de la référence, de la désignation, de la marque ou du modèle de moto,
   ou scannez le code-barres. Choisissez la pièce avec les flèches et **Entrée**.
2. Changez la quantité si besoin. La colonne Stock montre ce qui est disponible : une vente n'est
   jamais acceptée au-delà du stock.
3. À droite : la remise (si votre profil y a droit, dans la limite indiquée), le mode de paiement
   et, si le client le demande, un **nom sur la facture**. Aucune fiche client n'est créée.
4. Cliquez sur **Valider la vente**, ou appuyez sur **F9**.

La vente est enregistrée, le stock est diminué, et la facture s'affiche :

- **Imprimer le ticket** : ticket de caisse, format 80 mm ;
- **Imprimer la facture** : facture au format A4 ;
- **Enregistrer la facture en PDF** : crée un fichier PDF à l'endroit de votre choix.

### Facture ouverte : le client paie plus tard

1. Dans **Nouvelle vente**, ajoutez les pièces, écrivez le nom du client, puis **Garder ouverte**.
   Ou bien **Factures ouvertes**, puis **Ouvrir une facture**.
2. La facture reste dans **Factures ouvertes**. Ajoutez-y des pièces quand le client revient : elles
   sortent du stock tout de suite, au prix du jour où elles sont ajoutées.
3. Quand le client paie, ouvrez la facture, puis **Encaisser et imprimer**. Elle reçoit son numéro,
   passe dans les ventes du jour et l'impression se lance.

**Annuler la facture ouverte** remet toutes les pièces en stock.

### Retrouver une vente, réimprimer

**Menu : Historique des ventes.** Cherchez par numéro de facture, par nom ou par dates, puis
**Ouvrir**.

### Retour d'une pièce

Ouvrez la vente, cliquez sur **Retour** sur la ligne de la pièce, indiquez la quantité et le motif.
La pièce revient en stock.

### Annuler une vente

Ouvrez la vente, puis **Annuler la vente**. Les pièces reviennent en stock. La facture reste dans
l'historique avec la mention « annulée ».

## 3. Le catalogue

**Menu : Catalogue**

- **Rechercher** : tapez plusieurs mots, par exemple `plaquettes yamaha`.
- **Filtrer** par catégorie, marque ou état du stock (normal, faible, rupture).
- **Nouvelle pièce** : référence et désignation sont obligatoires. La marque et la catégorie se
  tapent directement ; elles sont créées si elles n'existent pas.
- **Fournisseur** : choisissez-le dans la fiche, ou laissez MotoStock le remplir à chaque achat. Il se
  voit sous le nom de la pièce et se cherche dans la barre de recherche.
- **Seuil minimum** : quand le stock atteint ce nombre, la pièce passe en « stock faible ».
- **Désactiver** : la pièce n'est plus proposée à la vente mais reste dans l'historique.

Le stock d'une pièce ne se change pas dans sa fiche : il bouge par un achat, une vente, un retour
ou un ajustement.

### Imprimer des étiquettes de prix

1. Dans **Pièces**, cochez les pièces voulues, puis **Imprimer les étiquettes**.
2. Choisissez la taille (40 × 20 mm par défaut) et le papier : feuille (étiquettes côte à côte, à
   découper ; A4 ou autre format choisi dans la fenêtre d'impression) ou imprimante à étiquettes.
3. Indiquez le nombre d'étiquettes par pièce (**Selon le stock** en met une par unité), puis **Imprimer**.

Chaque étiquette porte le nom, la marque, la référence, les initiales du fournisseur (si la pièce en
a un) et le prix de vente. Avec une imprimante à
étiquettes, réglez dans Windows la même taille de papier que celle choisie ici.

### Importer un catalogue

**Importer un fichier CSV ou Excel.** La première ligne du fichier contient les titres des
colonnes : `Référence` et `Désignation` sont obligatoires ; `Marque`, `Catégorie`,
`Modèles compatibles`, `Prix d'achat`, `Prix de vente`, `TVA`, `Quantité`, `Seuil minimum`,
`Emplacement` et `Code-barres` sont facultatives.

MotoStock vérifie d'abord le fichier et affiche ce qui sera importé et les lignes en erreur. Rien
n'est enregistré tant que vous n'avez pas cliqué sur **Importer**. Les références déjà présentes
sont ignorées.

## 4. Acheter aux fournisseurs

**Menu : Fournisseurs** pour créer et modifier les fournisseurs.

**Menu : Achats > Nouvel achat**

1. Choisissez le fournisseur et la date du bon d'achat.
2. Ajoutez les pièces, avec la quantité reçue et le prix d'achat hors taxes.
3. Laissez la case **Mettre à jour le prix d'achat des pièces** cochée si ces prix sont vos
   nouveaux prix d'achat.
4. **Valider l'achat** : le stock est augmenté aussitôt.

Seul le propriétaire peut annuler un achat (bouton dans le détail de l'achat). L'annulation est
refusée si une partie des pièces reçues a déjà été vendue.

## 5. Le stock

**Menu : Mouvements de stock** — le journal de tout ce qui a fait bouger le stock : achats,
ventes, retours, ajustements. Il se filtre par pièce, par type et par dates.

### Ajuster le stock

**Ajuster le stock** sert pour la casse, une perte ou une erreur. Choisissez la pièce, retirez ou
ajoutez une quantité, et indiquez le motif : il est obligatoire.

### Faire un inventaire

**Menu : Inventaire**

1. Ajoutez les pièces à compter : une par une, par catégorie, ou tout le catalogue.
2. Saisissez la quantité réellement présente en rayon. L'écart avec le logiciel s'affiche.
3. **Valider l'inventaire** : chaque écart est corrigé par un ajustement, visible dans les
   mouvements de stock. Les lignes laissées vides sont ignorées.

## 6. Tableau de bord et rapports

Le **tableau de bord** montre les ventes du jour, les pièces en rupture ou en stock faible, et la
valeur du stock.

**Menu : Rapports**

- **Ventes par période** : par jour, semaine ou mois, avec total HT, TVA et TTC ;
- **Pièces vendues et marges** : classement des pièces les plus vendues ;
- **Pièces dormantes** : pièces en stock qui ne se vendent plus ;
- **Réapprovisionnement** : pièces à recommander.

Chaque tableau s'exporte en **CSV**, **Excel** ou **PDF**.

## 7. Paramètres (propriétaire)

### TVA et réglages

- Créez vos taux de TVA (par exemple un taux normal, un taux réduit, et 0 % pour les pièces
  exonérées). Un seul taux est « par défaut » : il s'applique aux nouvelles pièces.
- Quand vous changez le pourcentage d'un taux utilisé, MotoStock indique combien de pièces sont
  concernées et demande confirmation. **Les factures déjà émises ne changent jamais.**
- Indiquez si vos prix sont saisis HT ou TTC. MotoStock calcule l'autre valeur.
- Si le magasin n'est pas assujetti à la TVA, décochez la case. Les factures n'affichent jamais la TVA : seulement les prix de vente et le total.

### Magasin et factures

Nom, adresse, téléphone et logo imprimés sur les factures, et format du numéro de facture.

### Utilisateurs

Créez un compte par personne, choisissez son profil, désactivez un compte, réinitialisez un mot
de passe.

### Profils et permissions

Un profil est une liste de permissions à cocher. Les profils **Vendeur** et **Magasinier** sont
fournis au départ et se modifient librement. Vous pouvez créer d'autres profils, ou en dupliquer
un. Chaque profil a aussi une **remise maximale**.

Un changement de profil s'applique tout de suite, sans redémarrer. Le profil **Propriétaire** a
tous les droits et ne peut pas être modifié ; il reste toujours au moins un compte Propriétaire actif.

### Journal d'activité

La trace des opérations sensibles : annulations, retours, ajustements de stock, changements de
prix, changements de TVA, de comptes et de profils. Il se filtre par utilisateur ou par profil.

## 8. Sauvegardes

**Menu : Paramètres > Sauvegardes**

- MotoStock fait **une sauvegarde automatique par jour** et garde les 14 dernières.
- **Sauvegarder maintenant** fait une copie immédiate.
- **Sauvegarder vers une clé USB ou un autre dossier** : à faire régulièrement. Une sauvegarde
  gardée hors du PC protège vos données en cas de panne ou de vol.
- **Restaurer** remplace toutes les données actuelles par celles d'une sauvegarde. La base
  actuelle est d'abord copiée par sécurité. Il faut ensuite se reconnecter.

Si, au démarrage, MotoStock annonce que la base ne peut pas être ouverte, choisissez la sauvegarde
la plus récente dans la liste proposée et cliquez sur **Restaurer la sauvegarde choisie**.

## 9. En cas de problème

| Problème | Que faire |
|---|---|
| Mot de passe oublié | Le propriétaire le réinitialise dans Paramètres > Utilisateurs. |
| Compte verrouillé | Attendre 15 minutes, ou faire réinitialiser le mot de passe. |
| « Stock insuffisant » à la vente | Vérifier le stock réel ; s'il est faux, faire un ajustement ou un achat. |
| « Action refusée » | Votre profil n'a pas cette permission : voir le propriétaire. |
| Une pièce n'apparaît pas à la vente | Elle est peut-être désactivée : cocher « Pièces désactivées » dans le catalogue. |
| Mot de passe du propriétaire perdu | Il ne peut pas être retrouvé. Créez toujours un second compte Propriétaire de secours. |
