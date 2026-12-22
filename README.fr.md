<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/hero-fr-dark-small.svg">
  <source media="(max-width: 600px)" srcset="docs/images/hero-fr-light-small.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-fr-dark.svg">
  <img src="docs/images/hero-fr-light.svg" width="100%" alt="TokenVeil. Écrivez normalement. Vous écrivez : Claire Morel (claire.morel@vauban.example) ne peut plus ouvrir 10.24.8.31 depuis que son mot de passe est Tulipe!47. L'IA reçoit PERSON_1, EMAIL_ADDRESS_1, IP_INTERNAL_1 et PASSWORD_1 à la place.">
</picture>

<p align="center">
  <a href="#installer"><b>Installer</b></a> &nbsp;·&nbsp;
  <a href="#claude-code-et-codex"><b>Claude Code et Codex</b></a> &nbsp;·&nbsp;
  <a href="#pour-toute-une-entreprise"><b>Entreprises</b></a> &nbsp;·&nbsp;
  <a href="#ce-qui-passe-au-travers"><b>Fuites mesurées</b></a> &nbsp;·&nbsp;
  <a href="docs/"><b>Documentation</b></a> &nbsp;·&nbsp;
  <a href="README.md"><b>English</b></a>
</p>

TokenVeil se place entre votre équipe et l'IA. Il repère les noms, les secrets et les numéros de compte dans ce que les gens envoient, remplace chacun par un jeton, puis remet les vraies valeurs dans la réponse. Vous l'hébergez. La détection tourne sur votre machine, sans carte graphique et sans appeler personne.

## Installer

Il faut Docker et 2 Go de mémoire libre au minimum, 3 Go recommandés : les modèles de détection prennent environ 1,2 Go une fois chargés, et chaque grand texte en cours d'analyse ajoute quelques centaines de mégaoctets. Les grandes analyses passent chacune leur tour, voir `heavy_analyses` dans [Configuration](docs/configuration.md).

```sh
curl -fsSLO https://raw.githubusercontent.com/Joopinhontas/tokenveil-oss/master/docker-compose.yml
docker compose up -d
docker compose logs tokenveil      # affiche votre code d'installation
```

Ouvrez `http://localhost:8500` et entrez le code. Cinq étapes suivent : votre compte, votre fournisseur d'IA, la connexion des employés, les outils que l'IA peut utiliser, et une vérification finale qui montre la détection à l'œuvre. Aucun fichier à modifier.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/shot-chat-fr-dark.webp">
  <img src="docs/images/shot-chat-fr-light.webp" width="100%" alt="Le chat, avec des données de démonstration : chaque valeur que l'IA ne voit jamais est marquée dans la conversation.">
</picture>

## Comment ça marche

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/flow-fr-dark-small.svg">
  <source media="(max-width: 600px)" srcset="docs/images/flow-fr-light-small.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/flow-fr-dark.svg">
  <img src="docs/images/flow-fr-light.svg" width="100%" alt="Votre équipe envoie Claire Morel à TokenVeil, dans votre réseau. TokenVeil envoie PERSON_1 au fournisseur d'IA, à l'extérieur. La réponse fait le même chemin en sens inverse.">
</picture>

Une même valeur garde le même jeton dans toute la conversation : l'IA peut donc suivre qui a fait quoi. Un clic montre exactement ce qu'elle a reçu.

| Vous écrivez | L'IA reçoit |
|---|---|
| `Claire Morel, 14 rue des Acacias, 1050 Ixelles` | `<PERSON_1>, <LOCATION_1>, <LOCATION_2>` |
| `IBAN BE71 0961 2345 6769` | `IBAN <IBAN_CODE_1>` |
| `appeler le +44 20 7946 0958 ou le 0470 12 34 56` | `appeler le <PHONE_NUMBER_1> ou le <PHONE_NUMBER_2>` |
| `SIRET 732 829 320 00074` | `SIRET <COMPANY_ID_1>` |
| `Serveur 10.24.8.31, mot de passe : Tulipe!47` | `Serveur <IP_INTERNAL_1>, mot de passe : <PASSWORD_1>` |

Des règles et des clés de contrôle s'occupent des numéros et des secrets. Trois petits modèles de langage trouvent les noms, les entreprises et les lieux. Les formats des pays francophones et anglophones sont couverts en premier, et [la liste par pays](docs/detection-countries.md) précise ce que chacun demande. Vos noms de projets, noms de code et autres mots maison vont dans les **Termes protégés**.

## Claude Code et Codex

Les deux fonctionnent comme avant. Leurs échanges passent par TokenVeil, y compris les fichiers qu'ils lisent et le résultat des commandes qu'ils lancent.

```sh
curl -fsSL https://tokenveil.example.com/connect/claude-code.sh | sh
curl -fsSL https://tokenveil.example.com/connect/codex.sh | sh
```

Votre serveur donne lui-même ces commandes, sans rien à installer, et une autre pour Windows. `disconnect` à la place de `connect` remet vos réglages comme ils étaient. Pour vous seul, sans serveur, lancez `tokenveil gateway`, puis `tokenveil setup claude-code`.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/shot-claude-code-fr-dark.webp">
  <img src="docs/images/shot-claude-code-fr-light.webp" width="100%" alt="La page Claude Code et Codex : une commande fait passer l'outil par TokenVeil.">
</picture>

Un secret revient sur votre écran, jamais dans une commande que l'IA veut lancer. Sinon, une page web piégée pourrait lui demander d'envoyer `<PASSWORD_1>` quelque part, et TokenVeil y mettrait le mot de passe.

## Pour toute une entreprise

<table>
<tr>
<td width="50%" valign="top">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/shot-contract-fr-dark.webp">
  <img src="docs/images/shot-contract-fr-light.webp" width="100%" alt="Page d'administration du contrat d'entreprise, avec des données de démonstration.">
</picture>

**Un contrat, tout le monde est couvert.** Branchez une fois le contrat IA de l'entreprise. Les employés se connectent et écrivent. La clé du fournisseur n'arrive jamais sur un poste.

</td>
<td width="50%" valign="top">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/shot-usage-fr-dark.webp">
  <img src="docs/images/shot-usage-fr-light.webp" width="100%" alt="Page de consommation, par personne, avec des données de démonstration.">
</picture>

**La consommation, sans espionner.** Jetons par personne, modèle et connexion, avec export CSV. Le contenu des messages n'est pas montré aux administrateurs.

</td>
</tr>
</table>

- **Connexion :** comptes locaux, LDAP ou Active Directory, et SSO en OpenID Connect (Entra ID, Google, Okta, Keycloak).
- **Comptes IA personnels :** coupés tant qu'un administrateur ne les autorise pas, fournisseur par fournisseur.
- **Stockage :** les conversations et les vraies valeurs sont chiffrées sur votre disque. Un conteneur, un volume, une commande pour sauvegarder.
- **Réseaux fermés :** avec un modèle installé chez vous, rien n'a besoin d'Internet.

| Fournisseur | Comment il se branche |
|---|---|
| Anthropic, OpenAI, Mistral, Gemini (payant) | Clé de l'organisation |
| Azure OpenAI | Application Entra ID ou clé de ressource |
| Amazon Bedrock | Clé IAM, rôle STS ou clé Bedrock |
| Google Vertex AI | Compte de service |
| GitHub Copilot Business, Enterprise | GitHub App de votre organisation |
| Ollama, vLLM, LM Studio | Adresse de votre serveur |

[Ce que les conditions de chaque fournisseur autorisent](docs/company-contracts.md), avec les sources.

## En cas de doute, il bloque

Si la détection échoue, si la base est verrouillée ou si un fichier est illisible, le message ne part pas. Une erreur vous dit pourquoi. Aucun chemin du code n'envoie le texte d'origine en secours.

TokenVeil n'a pas de télémétrie et ne charge rien chez un tiers.

## Ce qui passe au travers

Aucun détecteur n'attrape toutes les valeurs sensibles, celui-ci compris. Nous le mesurons donc, sur des textes que les auteurs des règles n'avaient jamais vus.

205 textes et 941 valeurs sensibles, écrits par quelqu'un qui n'a pas écrit les règles, et jamais lus par personne pendant les réglages du moteur :

| Test à l'aveugle | Valeurs passées entières | Texte ordinaire masqué à tort |
|---|---|---|
| Textes de bureau (mails, contrats, comptes rendus) | 3,8 % (9 sur 236) | 8,4 % |
| Cas difficiles (voix dictée, journaux, tickets) | 5,8 % (26 sur 449) | 2,4 % |
| Ce qu'envoie un agent de code (terminal, configuration, `git log`) | 9,4 % (24 sur 256) | 4,9 % |

**Face aux autres détecteurs open source**, sur les mêmes textes, chacun avec ses réglages par défaut, dans un conteneur sans réseau :

| Outil | Valeurs passées entières | Texte ordinaire masqué à tort |
|---|---|---|
| **TokenVeil** | **6,3 %** | 5,2 % |
| pii-roundtrip | 14,7 % | 26,0 % |
| PrivAiTe | 29,6 % | 10,9 % |
| Presidio, langue détectée par texte | 33,3 % | 30,0 % |
| PII Guard | 34,1 % | 3,6 % |
| Presidio en anglais (le défaut de LiteLLM) | 44,0 % | 23,9 % |
| maskwire (règles seules, sans les noms) | 90,3 % | 0 % |

À lire pour ce que c'est : notre test, sur notre terrain. Les textes couvrent ce pour quoi TokenVeil est fait (formats français, journaux, agents de code), et le moteur a été réglé sur une autre moitié du même jeu. [Les textes, le juge et le conteneur de chaque outil sont dans `bench/`](bench/) : refaites la mesure et dites-nous où nous nous trompons.

[La méthode et les autres tests](docs/detection.md).

**Ce qu'il ne fait pas**

- Il cache des valeurs, pas le sens. « Le seul dentiste de notre village » désigne toujours quelqu'un.
- Il lit surtout le français et l'anglais. Dans les autres langues, il trouve des formats et des noms, avec plus d'oublis.
- Les images ne peuvent pas être fouillées. La passerelle les bloque, et elles sont grisées dans les copies masquées des documents.
- Ce n'est pas une anonymisation au sens du RGPD : vous gardez la clé, les données restent donc personnelles.

Pour un texte important, lisez l'aperçu avant d'envoyer.

## Projets

*En développement.* Instructions et fichiers partagés, conversations à plusieurs, exécution de code, recherche web et connecteurs, avec le même voile sur tout ce qui sort.

## Documentation

La documentation est en anglais.

| Pour | Lire |
|---|---|
| Mettre en place HTTPS, LDAP, le SSO ou un réseau fermé | [Installation](docs/install.md) |
| Sauvegarder, mettre à jour, diagnostiquer | [Exploitation](docs/operations.md) |
| Tout régler par fichiers ou variables d'environnement | [Configuration](docs/configuration.md) |
| Empêcher les développeurs de contourner la passerelle | [Verrouillage](docs/lockdown.md) |
| Comprendre les garanties et le code | [Architecture et contrats](docs/CONTRACTS.md) |

Écrit en Rust et en Svelte, livré en un seul programme. Pour le construire vous-même : `cargo build --release`, puis `tools/models/fetch.sh models`.

## Licence

[Apache 2.0](LICENSE). Pas d'édition payante, pas de limite d'utilisateurs.

Les modèles sont [openmasq ner-multilingual](https://huggingface.co/openmasq/ner-multilingual) (Apache-2.0), [eu-pii-anonimization-multilang-v3](https://huggingface.co/bardsai/eu-pii-anonimization-multilang-v3) de bards.ai (Apache-2.0) et [rampart](https://huggingface.co/nationaldesignstudio/rampart) de National Design Studio ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)). TokenVeil n'est affilié à aucun des fournisseurs d'IA cités ici.
