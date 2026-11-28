# MotoStock — Guide d'installation

## Ce qu'il faut

- Un PC sous Windows 10 ou Windows 11 (64 bits), 4 Go de mémoire.
- Le fichier d'installation `MotoStock_1.0.0_x64-setup.exe`.
- Aucune connexion Internet n'est nécessaire pour utiliser MotoStock.

MotoStock utilise le composant Microsoft « WebView2 », déjà présent sur Windows 11 et sur la
plupart des Windows 10. S'il manque, l'installateur le télécharge : dans ce cas seulement, une
connexion Internet est nécessaire pendant l'installation.

## Installer

1. Double-cliquez sur `MotoStock_1.0.0_x64-setup.exe`.
2. Suivez les écrans de l'installateur (Suivant, Installer, Terminer).
3. Lancez MotoStock depuis le menu Démarrer ou le raccourci du bureau.

L'installation se fait pour l'utilisateur Windows connecté et ne demande pas de droits
d'administrateur.

## Premier lancement

Au premier lancement, MotoStock demande de créer le compte **Propriétaire** : choisissez un
identifiant et un mot de passe d'au moins 8 caractères. Il n'existe aucun mot de passe par défaut.
Notez ce mot de passe dans un endroit sûr : le Propriétaire est le seul à pouvoir créer les autres
comptes et réinitialiser les mots de passe.

Ensuite, dans l'ordre :

1. **Paramètres > TVA et réglages** : vérifiez la devise et le nombre de décimales, indiquez si vos
   prix sont saisis HT ou TTC, puis créez vos taux de TVA. Le nombre de décimales ne peut plus
   être changé une fois des pièces enregistrées.
2. **Paramètres > Magasin et factures** : nom, adresse, téléphone et logo du magasin.
3. **Catalogue** : ajoutez vos pièces, ou importez-les depuis un fichier CSV ou Excel.
4. **Paramètres > Utilisateurs** : créez un compte par personne.

## Où sont les données

Toutes les données sont dans un seul dossier, en dehors du dossier du programme :

```text
C:\ProgramData\MotoStock\stock.db        la base de données
C:\ProgramData\MotoStock\Backups\        les sauvegardes
```

Le dossier `ProgramData` est masqué par Windows : tapez le chemin directement dans la barre
d'adresse de l'Explorateur de fichiers.

## Mettre à jour

Installez simplement la nouvelle version par-dessus l'ancienne. Les données sont conservées. Si la
nouvelle version modifie la structure de la base, MotoStock fait d'abord une copie de sécurité
dans le dossier `Backups`, puis met la base à jour au premier lancement.

## Désinstaller et réinstaller

La désinstallation (Paramètres Windows > Applications > MotoStock > Désinstaller) retire le
programme, mais **ne supprime jamais vos données** : le dossier `C:\ProgramData\MotoStock` reste
en place. Si vous réinstallez MotoStock sur ce PC, vous retrouvez vos comptes, votre catalogue,
vos ventes et vos sauvegardes.

Pour effacer définitivement les données, supprimez vous-même le dossier
`C:\ProgramData\MotoStock` après la désinstallation.

## Changer de PC

1. Sur l'ancien PC : **Paramètres > Sauvegardes > Sauvegarder vers une clé USB ou un autre dossier**.
2. Sur le nouveau PC : installez MotoStock, créez un compte Propriétaire provisoire, puis
   **Paramètres > Sauvegardes > Restaurer depuis un fichier** et choisissez le fichier de la clé.
3. Reconnectez-vous avec vos comptes habituels : ils viennent de la sauvegarde.
