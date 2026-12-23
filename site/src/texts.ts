// What the site says around the documentation. Some of these texts hold links.
const en = {
  title: 'Self-hosted monitoring for Laravel',
  description:
    'Errors, slow routes, N+1 queries, jobs and scheduled tasks of your Laravel application, in one program that you host.',
  hero: {
    intro:
      'Veille shows the requests, jobs, commands and scheduled tasks of your Laravel application, with their SQL queries and errors. You add a package to the application and run one program, which keeps its data in SQLite.',
    others:
      'Also available for <a href="/docs/laravel-go/">Laravel for Go</a> and <a href="/docs/laravel-rust/">Laravel for Rust</a>.',
    guide: 'Read the installation guide'
  },
  lamp: {
    legend: 'The lamp of the dashboard compares your traffic with a usual day',
    levels: ['Calm', 'Usual', 'Busy', 'Exceptional']
  },
  issues: {
    title: 'Issues to resolve or ignore',
    text: 'Errors, slow routes, N+1 queries and scheduled tasks that did not run are grouped into issues. A resolved issue comes back if it happens again.',
    image: 'The issues of an application'
  },
  trace: {
    title: 'A request, and everything it caused',
    text: 'Each trace shows a request with its SQL queries, its outgoing requests and the jobs that it started. A failed job leads back to the request that queued it.',
    image: 'The timeline of a trace: a request, its queries, its job and its error'
  },
  before: {
    title: 'Before you install it',
    points: [
      {
        name: 'Masking',
        text: 'SQL values are masked in your application, before anything is sent. So are quoted values, emails, tokens, IP addresses and long numbers in error messages. An unquoted name stays visible, unless you <a href="/docs/configuration/#packages">mask the whole message</a>.'
      },
      {
        name: 'When Veille is down',
        text: 'The package does not wait for Veille. Your application keeps working, and the dashboard later shows how many events were lost.'
      },
      {
        name: 'Alerts',
        text: 'Veille <a href="/docs/alerts/">alerts you by webhook or email</a> when a new error appears, the scheduler stops or requests dry up. There is no threshold to set.'
      },
      {
        name: 'Settings',
        text: 'Every setting is optional. Environment variables change the retention, the sampling rate, the masking and <a href="/docs/configuration/">more</a>.'
      },
      {
        name: 'Size and backup',
        text: 'Veille is one program of about 14 MB. To back it up, stop it and copy one folder.'
      },
      {name: 'Data', text: 'It stays on your server, except in the alerts that you set up.'}
    ]
  },
  frameworks: {
    title: 'Supported frameworks',
    needs: {
      laravel: 'Laravel 13.17 and PHP 8.4, or later',
      go: 'Laravel for Go 0.5 or later',
      rust: 'Laravel for Rust 0.5'
    },
    platforms:
      'Veille runs <a href="/docs/docker/">with Docker</a>, <a href="/docs/kubernetes/">in Kubernetes</a> or, for a PHP application, <a href="/docs/laravel/">with an Artisan command</a>. It supports Linux, and Macs with Apple silicon.'
  },
  footer: {
    license:
      'Veille is coded by an AI agent, supervised by a human, and open source under the <a href="https://github.com/fouteox/veille/blob/HEAD/LICENSE">MIT license</a>.',
    trademark:
      'It is an independent project, not affiliated with or endorsed by Laravel. Laravel is a trademark of Laravel Holdings, Inc.'
  }
}

const fr: typeof en = {
  title: 'Le monitoring auto-hébergé pour Laravel',
  description:
    'Les erreurs, les routes lentes, les N+1, les jobs et les tâches planifiées de votre application Laravel, dans un seul programme que vous hébergez.',
  hero: {
    intro:
      'Veille montre les requêtes, les jobs, les commandes et les tâches planifiées de votre application Laravel, avec leurs requêtes SQL et leurs erreurs. Vous ajoutez un paquet à l’application et lancez un seul programme, qui garde ses données dans SQLite.',
    others:
      'Existe aussi pour <a href="/fr/docs/laravel-go/">Laravel for Go</a> et <a href="/fr/docs/laravel-rust/">Laravel for Rust</a>.',
    guide: 'Lire le guide d’installation'
  },
  lamp: {
    legend: 'La lampe du tableau de bord compare votre trafic à un jour habituel',
    levels: ['Calme', 'Habituel', 'Fort', 'Exceptionnel']
  },
  issues: {
    title: 'Des problèmes à résoudre ou à ignorer',
    text: 'Les erreurs, les routes lentes, les N+1 et les tâches planifiées non lancées sont regroupés en problèmes. Un problème résolu réapparaît s’il se reproduit.',
    image: 'Les problèmes d’une application'
  },
  trace: {
    title: 'Une requête, et tout ce qu’elle a provoqué',
    text: 'Chaque trace montre une requête avec ses requêtes SQL, ses appels sortants et les jobs qu’elle a lancés. Un job en échec ramène à la requête qui l’a mis en file.',
    image: 'Le déroulement d’une trace : une requête, ses requêtes SQL, son job et son erreur'
  },
  before: {
    title: 'Avant de l’installer',
    points: [
      {
        name: 'Masquage',
        text: 'Les valeurs SQL sont masquées dans votre application, avant tout envoi. Dans les messages d’erreur, les valeurs entre guillemets, les e-mails, les jetons, les adresses IP et les longs nombres le sont aussi. Un nom sans guillemets reste visible, sauf si vous <a href="/fr/docs/configuration/#paquets">masquez tout le message</a>.'
      },
      {
        name: 'Quand Veille est arrêtée',
        text: 'Le paquet n’attend pas Veille. Votre application continue de fonctionner, et le tableau de bord indique ensuite combien d’événements ont été perdus.'
      },
      {
        name: 'Alertes',
        text: 'Veille <a href="/fr/docs/alerts/">vous alerte par webhook ou par e-mail</a> quand une nouvelle erreur apparaît, que le planificateur s’arrête ou que les requêtes se tarissent. Il n’y a aucun seuil à régler.'
      },
      {
        name: 'Réglages',
        text: 'Tous les réglages sont facultatifs. Des variables d’environnement changent la durée de conservation, le taux d’échantillonnage, le masquage et <a href="/fr/docs/configuration/">d’autres choses encore</a>.'
      },
      {
        name: 'Taille et sauvegarde',
        text: 'Veille est un seul programme d’environ 14 Mo. Pour la sauvegarder, arrêtez-la et copiez un dossier.'
      },
      {name: 'Données', text: 'Elles restent sur votre serveur, sauf dans les alertes que vous configurez.'}
    ]
  },
  frameworks: {
    title: 'Frameworks pris en charge',
    needs: {
      laravel: 'Laravel 13.17 et PHP 8.4, ou plus récents',
      go: 'Laravel for Go 0.5 ou plus récent',
      rust: 'Laravel for Rust 0.5'
    },
    platforms:
      'Veille tourne <a href="/fr/docs/docker/">avec Docker</a>, <a href="/fr/docs/kubernetes/">dans Kubernetes</a> ou, pour une application PHP, <a href="/fr/docs/laravel/">avec une commande Artisan</a>. Elle prend en charge Linux et les Mac à puce Apple.'
  },
  footer: {
    license:
      'Veille est codée par un agent IA, supervisé par un humain, et open source sous <a href="https://github.com/fouteox/veille/blob/HEAD/LICENSE">licence MIT</a>.',
    trademark:
      'C’est un projet indépendant, ni affilié à Laravel ni approuvé par Laravel. Laravel est une marque de Laravel Holdings, Inc.'
  }
}

export const textsIn = (language: string): typeof en => (language === 'fr' ? fr : en)
