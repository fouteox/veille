// What a search engine or a shared link shows of each page of docs/. Apart from the pages, because GitHub would show a
// front matter as a table. The site can show the pages of the last release: until then, keep the former name of a page
// and announce nothing new.
// A page that is not here keeps its name as its title: in a menu it is clear, in a list of results it is not always.
export const titles: Record<string, Record<'en' | 'fr', string>> = {
  alerts: {
    en: 'Alerts for Laravel and Symfony applications',
    fr: 'Alertes pour les applications Laravel et Symfony'
  },
  alternatives: {
    en: 'An open source alternative to Laravel Nightwatch',
    fr: 'Une alternative open source à Laravel Nightwatch'
  },
  assistants: {
    en: 'MCP server for Laravel and Symfony errors',
    fr: 'Serveur MCP pour les erreurs Laravel et Symfony'
  },
  docker: {
    en: 'Laravel and Symfony monitoring with Docker',
    fr: 'Monitoring de Laravel et de Symfony avec Docker'
  },
  installation: {
    en: 'Install monitoring for Laravel and Symfony',
    fr: 'Installer un monitoring pour Laravel et Symfony'
  },
  kubernetes: {
    en: 'Laravel and Symfony monitoring in Kubernetes',
    fr: 'Monitoring de Laravel et de Symfony dans Kubernetes'
  },
  laravel: {
    en: 'Self-hosted monitoring for Laravel in PHP',
    fr: 'Monitoring auto-hébergé pour Laravel en PHP'
  },
  'laravel-go': {
    en: 'Self-hosted Laravel for Go monitoring',
    fr: 'Monitoring auto-hébergé pour Laravel for Go'
  },
  'laravel-rust': {
    en: 'Self-hosted Laravel for Rust monitoring',
    fr: 'Monitoring auto-hébergé pour Laravel for Rust'
  },
  'personal-data': {
    en: 'Personal data and the GDPR in Veille',
    fr: 'Données personnelles et RGPD dans Veille'
  },
  symfony: {
    en: 'Self-hosted monitoring for Symfony',
    fr: 'Monitoring auto-hébergé pour Symfony'
  }
}

export const descriptions: Record<string, Record<'en' | 'fr', string>> = {
  alerts: {
    en: 'Be told by Slack, Discord, another webhook or email when an application meets a new error, its scheduler stops or its requests stop arriving.',
    fr: 'Soyez prévenu par Slack, Discord, un autre webhook ou e-mail : nouvelle erreur dans votre application, planificateur arrêté, plus aucune requête.'
  },
  alternatives: {
    en: 'Veille compared with Laravel Nightwatch, Pulse, Telescope and Sentry: where each one runs, what it costs, and when to choose another tool.',
    fr: 'Veille face à Laravel Nightwatch, Pulse, Telescope et Sentry : où chacun tourne, ce qu’il coûte, et quand choisir un autre outil.'
  },
  architecture: {
    en: 'How Veille works: a package in each application, a Unix socket, optional relays, and one program that keeps its data in SQLite.',
    fr: 'Comment Veille fonctionne : un paquet dans chaque application, une socket Unix, des relais facultatifs et un programme qui écrit dans SQLite.'
  },
  assistants: {
    en: 'Let your coding assistant read the errors, traces and slow queries of your applications through MCP. It cannot change anything.',
    fr: 'Laissez votre assistant de code lire par MCP les erreurs, les traces et les requêtes SQL lentes de vos applications, sans rien pouvoir changer.'
  },
  benchmarking: {
    en: 'Measure what Veille adds to each request of a PHP, Go or Rust application: PHPBench, Callgrind, two dedicated machines.',
    fr: 'Mesurez ce que Veille ajoute à chaque requête en PHP, Go ou Rust : PHPBench, Callgrind, deux machines dédiées.'
  },
  configuration: {
    en: 'Every setting of Veille and of its packages: retention, sampling, masking, log, password, alerts and links to your code.',
    fr: 'Tous les réglages de Veille et de ses paquets : conservation, échantillonnage, masquage, journal, mot de passe, alertes et liens vers votre code.'
  },
  docker: {
    en: 'Run Veille in Docker next to your Laravel or Symfony application, with Compose, Sail, Coolify or Dokploy.',
    fr: 'Lancez Veille dans Docker à côté de votre application Laravel ou Symfony, avec Compose, Sail, Coolify ou Dokploy.'
  },
  installation: {
    en: 'Install self-hosted monitoring for Laravel, in PHP, Go or Rust, and for Symfony: add a package to your application, then run one program.',
    fr: 'Installez un monitoring auto-hébergé pour Laravel, en PHP, Go ou Rust, et pour Symfony : un paquet à ajouter à l’application, puis un seul programme à lancer.'
  },
  kubernetes: {
    en: 'Install Veille in k3s or any other Kubernetes cluster with its Helm chart, and connect your applications to it.',
    fr: 'Installez Veille dans k3s ou un autre cluster Kubernetes avec son chart Helm, et reliez-y vos applications.'
  },
  'laravel-go': {
    en: 'Monitor the requests, jobs, commands, scheduled tasks, SQL queries and errors of a Laravel for Go application.',
    fr: 'Suivez les requêtes, les jobs, les commandes, les tâches planifiées, les requêtes SQL et les erreurs d’une application Laravel for Go.'
  },
  'laravel-rust': {
    en: 'Monitor the requests, jobs, commands, scheduled tasks, SQL queries and errors of a Laravel for Rust application.',
    fr: 'Suivez les requêtes, les jobs, les commandes, les tâches planifiées, les requêtes SQL et les erreurs d’une application Laravel for Rust.'
  },
  symfony: {
    en: 'Monitor a Symfony application with one Composer package: requests, Messenger, Scheduler, commands, Doctrine queries and errors.',
    fr: 'Suivez une application Symfony avec un seul paquet Composer : requêtes, Messenger, Scheduler, commandes, requêtes SQL de Doctrine et erreurs.'
  },
  laravel: {
    en: 'Monitor a Laravel application in PHP with one Composer package and one Artisan command, on your computer or on a server.',
    fr: 'Suivez une application Laravel en PHP avec un paquet Composer et une commande Artisan, sur votre ordinateur ou sur un serveur.'
  },
  limits: {
    en: 'What Veille does not record, how much it can store, and when it can lose events.',
    fr: 'Ce que Veille n’enregistre pas, ce qu’elle peut stocker, et quand elle peut perdre des événements.'
  },
  maintenance: {
    en: 'Update Veille and its packages, back up and restore its data, stop monitoring an application, or uninstall everything.',
    fr: 'Mettez à jour Veille et ses paquets, sauvegardez et restaurez ses données, retirez une application ou désinstallez tout.'
  },
  network: {
    en: 'Open the dashboard from your computer or your phone without a domain name, through SSH or Tailscale, and monitor other machines.',
    fr: 'Ouvrez le tableau de bord depuis votre ordinateur ou votre téléphone sans nom de domaine, par SSH ou Tailscale, et suivez d’autres machines.'
  },
  nightly: {
    en: 'Each night, a coding assistant reads the errors of your application and proposes a fix in a pull request that you review.',
    fr: 'Chaque nuit, un assistant de code lit les erreurs de votre application et propose une correction dans une pull request que vous relisez.'
  },
  protocol: {
    en: 'The format of the events that the packages send to Veille, in MessagePack over a Unix socket.',
    fr: 'Le format des événements que les paquets envoient à Veille, en MessagePack sur une socket Unix.'
  },
  'personal-data': {
    en: 'What Veille can hold about the users of your application, for the GDPR: which data, how long, where it goes, and how to erase it.',
    fr: 'Ce que Veille peut garder sur les utilisateurs de votre application, pour le RGPD : quelles données, combien de temps, où elles vont et comment les effacer.'
  }
}
