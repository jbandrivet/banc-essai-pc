# Banc d'essai PC

Mesure la puissance d'un ordinateur sous Linux et dit à quoi il est bon :
jeux vidéo, station de travail, serveur, multimédia, bureautique.
Look Ubuntu « Human » de 2008.

## Installer

Télécharger le paquet `.deb` de la [dernière version](https://github.com/jbandrivet/banc-essai-pc/releases/latest), puis :

    sudo apt install ./banc-essai-pc_*_amd64.deb

Ou prendre l'exécutable `banc-essai-pc` de la même page : il marche seul, sans installation.

Installé par le paquet, le programme se met à jour tout seul : au démarrage, il regarde la dernière version
publiée ici et l'installe en silence (jamais pendant un essai, pour ne pas fausser les mesures). La nouvelle
version sert au lancement suivant. L'exécutable seul signale juste qu'une nouvelle version existe.

## Lancer

Double-cliquer sur `banc-essai-pc` (ou `./banc-essai-pc` dans un terminal), puis **Tout tester**.
Le programme marche seul : rien à installer. Il a besoin d'OpenGL 3.3 (toute carte graphique depuis 2010 environ).

Sans fenêtre (serveur, SSH) :

    ./banc-essai-pc --mesure [dossier]   processeur, mémoire, disque
    ./banc-essai-pc --gpu                carte graphique (EGL, sans écran)
    ./banc-essai-pc --connexion          connexion Internet
    ./banc-essai-pc --rapport [f.pdf] [--dossier D] [--chauffe s]   tous les essais + rapport PDF

Le bouton **Rapport PDF** enregistre le rapport (verdict, machine, essais, courbes de chauffe) à côté du programme,
ou dans le dossier personnel quand il est installé par le paquet, puis l'ouvre.

## Les essais

| Essai | Ce qui est mesuré | Durée |
|---|---|---|
| Processeur | 5 travaux (nombres premiers, compression, tri, matrices, fractale) sur un cœur puis sur tous | 15 s |
| Mémoire vive | lecture, écriture, copie (Go/s) et temps d'accès au hasard (ns) | 12 s |
| Disque | écriture puis lecture d'un fichier de 1 Go sans le cache de Linux, puis lectures de 4 Ko au hasard | 20 s |
| Carte graphique 2D | 30 000 images transparentes par écran, puis 2 000 petits dessins séparés | 9 s |
| Carte graphique 3D | scène de jeu en 1920 × 1080 : 300 objets texturés, rendu en 3 passes (géométrie, 6 lampes, halo) | 8 s |
| Carte graphique 3D extrême | scène très lourde en 3840 × 2160 pour les grosses cartes : 1 600 objets (79 millions de triangles par image avec l'ombre), ombres douces du soleil, 48 lampes, ombre des recoins, brume éclairée, halo | 10 s |
| Résolutions | la scène extrême en 720p, 1080p, 1440p, 4K et 8K : images par seconde à chacune, et jusqu'où la carte reste fluide (60 images/s) et jouable (30) ; « impossible » si la carte ne sait pas dessiner une image aussi grande | 20 s |
| Connexion Internet | câble ou Wi-Fi (bande, signal, vitesse de la liaison), temps de réponse de la box et d'Internet, débit en réception (4 téléchargements en même temps pendant 8 s) et en envoi, temps de réponse quand la ligne est pleine ; dit à quoi la connexion suffit (films 4K, appels vidéo, jeux en ligne…) et ce qui la freine (câble limité à 100 Mbit/s, Wi-Fi faible…) | 30 s |
| Chauffe | tous les cœurs à fond (et la carte graphique si coché) pendant 1 à 10 min ; courbes de puissance, fréquence, températures | 2 min |

Les essais de la carte graphique passent en plein écran et affichent les images par seconde (FPS) en direct ; Échap arrête l'essai.

Le fichier d'essai du disque (`.banc-essai-pc.tmp`) est effacé à la fin, et au prochain lancement s'il restait.

L'essai de la connexion échange des données sans signification avec le serveur de mesure public de Cloudflare
(speed.cloudflare.com). Quand Cloudflare refuse (trop de mesures d'affilée), la réception est mesurée avec le
fichier d'essai d'OVH (proof.ovh.net). Il a besoin de `curl` et `ping`. La connexion ne change pas les notes
du verdict (elle dépend de la box, pas de l'ordinateur), mais elle y ajoute ses remarques.

## Les points

1000 points = un PC de jeu milieu de gamme récent (processeur 6 cœurs de 2023 type Ryzen 5 7600, carte RTX 4060, SSD NVMe Gen 4, DDR5).

Les références ont été calées le 2026-12-04 sur deux machines réelles :

| Machine | Processeur 1 cœur / tous | Mémoire | Disque | 2D | 3D | 3D extrême |
|---|---|---|---|---|---|---|
| PC de bureau : i7-12700KF, RTX 5070 Ti, DDR4, NVMe | 991 / 1116 | 818 | 832 | 1706 | 2310 | 2303 |
| Portable : i7-11370H, Iris Xe, LPDDR4x, NVMe | 754–804 / 317–324 | 505 | 920 | 232–244 | 176–186 | 180 |

La scène 3D écarte un peu plus les cartes que les jeux réels (×19 entre ces deux cartes contre ×13 en jeu) :
l'échelle 3D est donc légèrement aplatie (`points = 1000 × (images/s ÷ 740)^0,87`) pour coller aux écarts vus en jeu.

Sur une grosse carte, la scène 3D normale dépasse 1 900 images/s : c'est alors le processeur et le pilote qui limitent,
et elle départage mal les cartes haut de gamme. La scène extrême (136 images/s sur la RTX 5070 Ti, 8,6 sur l'Iris Xe)
reste limitée par la carte : `points = 1000 × (images/s ÷ 55)^0,92`. Quand elle est faite, la note « Jeux vidéo »
prend la moyenne des deux scènes.

Résolutions mesurées le 2026-12-05 (images par seconde, scène extrême) :

| Carte | 720p | 1080p | 1440p | 4K | 8K |
|---|---|---|---|---|---|
| RTX 5070 Ti | 248 | 218 | 187 | 129 | 46 |
| Iris Xe (i7-11370H) | 16 | 14 | 12 | 8,2 | 3,0 |

Sur une petite carte, les images par seconde baissent peu en dessous de la 4K : la scène compte tant
de triangles que c'est leur nombre, et non celui des pixels, qui limite.

## Le verdict

Pour chaque usage, une note sur 10 : 7 quand l'ordinateur a juste ce qu'il faut, 10 quand il a trois fois plus.
Quelques limites fermes : pas d'accélération 3D (pilote absent) → jeux impossibles ; moins de 8 Go → jeux récents impossibles ;
disque dur classique → bureautique et serveur plafonnés. Une perte de puissance à la chauffe enlève des points
(surtout pour la station de travail). Les raisons sont écrites sous chaque note.

Pour les jeux vidéo, le verdict dit aussi en quelle résolution on peut jouer aux jeux récents. C'est une estimation
tirée des points 3D : une carte de 1000 points (classe RTX 4060) fait, en réglages élevés, environ 95 images/s en
720p, 65 en 1080p, 47 en 1440p et 25 en 4K, et les autres cartes en proportion de leurs points. Fluide = 60 images/s,
jouable = 30 ; les réglages bas donnent environ deux fois plus d'images. Exemples : Iris Xe → « trop lourds en
réglages élevés ; en réglages bas, jouable jusqu'en 720p » ; RTX 5070 Ti → « fluide jusqu'en 1440p, jouable jusqu'en 4K ».

## Construire

    cargo build --release                   # pour ce PC
    sh packaging/construire.sh              # binaire portable (compilé dans Ubuntu 22.04 par docker)
    sh packaging/make-deb.sh                # paquet banc-essai-pc_<version>_amd64.deb (+ binaire portable)

Le binaire portable ne demande qu'une glibc 2.35 ou plus récente (Ubuntu 22.04, Debian 12, Mint 21…).

Licence GPL 3 ou ultérieure — © 2026 Jean-Baptiste Andrivet.
