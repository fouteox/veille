import {repository} from './links.ts'

// What the site says around the documentation. Some of these texts hold links.
const en = {
  title: 'Self-hosted monitoring for Laravel and Symfony',
  description:
    'An open source alternative to Laravel Nightwatch that you host: errors, slow routes, N+1 queries, jobs and scheduled tasks, for Laravel and Symfony.',
  hero: {
    intro:
      'Veille shows the requests, jobs, commands and scheduled tasks of your Laravel applications, in PHP, Go or Rust, and of your Symfony ones, with their SQL queries and errors. Add the package for your framework, then run one program, which keeps its data in SQLite. It is an open source alternative to Laravel Nightwatch.',
    guide: 'Read the installation guide',
    demo: 'Try the demo'
  },
  lamp: {
    legend: 'The lamp of the dashboard compares your traffic with a usual day',
    levels: ['Calm', 'Usual', 'Busy', 'Exceptional']
  },
  issues: {
    title: 'Issues to resolve or ignore',
    text: 'Errors, slow routes, N+1 queries and scheduled tasks that did not run are grouped into issues. A resolved issue comes back if it happens again.',
    image:
      'The issues of an application: an error that came back, a failure, a slow route, an N+1 query and a missed task'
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
        text: 'SQL values are masked in your application, before anything is sent. So are quoted values, emails, most tokens, IP addresses and long numbers in error messages and in the log. An unquoted name stays visible, unless you <a href="/docs/configuration/#packages">mask the whole message</a>.'
      },
      {
        name: 'When Veille is down',
        text: 'The package does not wait for Veille. Your application keeps working, and the dashboard later shows how many events were lost.'
      },
      {
        name: 'Alerts',
        text: 'Veille <a href="/docs/alerts/">alerts you by webhook or email</a> when a new error appears, the scheduler stops or requests stop arriving. There is no threshold to set.'
      },
      {
        name: 'Settings',
        text: 'Every setting is optional. <a href="/docs/configuration/">Environment variables</a> change the retention, the sampling rate, the masking and more.'
      },
      {
        name: 'Size and backup',
        text: 'Veille is one program of about 14 MB. To back it up, stop it and copy one folder.'
      },
      {
        name: 'Data',
        text: 'It stays on your server, except what you choose to send: alerts, what a coding assistant reads and the issues you create. You can <a href="/docs/network/#open-the-dashboard-from-another-computer">open the dashboard from your computer or your phone</a> without a domain name.'
      }
    ]
  },
  frameworks: {
    title: 'Supported frameworks',
    needs: {
      laravel: 'Laravel 13.17 and PHP 8.4, or later',
      go: 'Laravel for Go 0.5 or later',
      rust: 'Laravel for Rust 0.5, 0.6 or 0.7',
      symfony: 'Symfony 7.4 and PHP 8.4, or later'
    },
    platforms:
      'Veille runs <a href="/docs/docker/">with Docker</a>, <a href="/docs/kubernetes/">in Kubernetes</a>, <a href="/docs/installation/#the-program-alone">on its own</a> or, for a PHP application, with a command of <a href="/docs/laravel/">Laravel</a> or <a href="/docs/symfony/">Symfony</a>. It supports Linux, and Macs with Apple silicon.'
  },
  footer: {
    license: `Veille is coded by an AI agent, supervised by a human, and <a href="${repository}">open source</a> under the <a href="${repository}/blob/HEAD/LICENSE">MIT license</a>.`,
    trademark:
      'It is an independent project, not affiliated with or endorsed by Laravel or Symfony. Laravel is a trademark of Laravel Holdings, Inc. Symfony is a trademark of Symfony SAS.'
  }
}

const fr: typeof en = {
  title: 'Le monitoring auto-hébergé pour Laravel et Symfony',
  description:
    'Une alternative open source à Laravel Nightwatch, à héberger soi-même : erreurs, routes lentes, N+1, jobs et tâches planifiées, pour Laravel et Symfony.',
  hero: {
    intro:
      'Veille montre les requêtes, les jobs, les commandes et les tâches planifiées de vos applications Laravel, en PHP, en Go ou en Rust, et de vos applications Symfony, avec leurs requêtes SQL et leurs erreurs. Ajoutez le paquet de votre framework, puis lancez un seul programme, qui garde ses données dans SQLite. C’est une alternative open source à Laravel Nightwatch.',
    guide: 'Lire le guide d’installation',
    demo: 'Essayer la démonstration'
  },
  lamp: {
    legend: 'La lampe du tableau de bord compare votre trafic à un jour habituel',
    levels: ['Calme', 'Habituel', 'Fort', 'Exceptionnel']
  },
  issues: {
    title: 'Des problèmes à résoudre ou à ignorer',
    text: 'Les erreurs, les routes lentes, les N+1 et les tâches planifiées non lancées sont regroupés en problèmes. Un problème résolu réapparaît s’il se reproduit.',
    image:
      'Les problèmes d’une application : une erreur réapparue, un échec, une route lente, un N+1 et une tâche non lancée'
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
        text: 'Les valeurs SQL sont masquées dans votre application, avant tout envoi. Dans les messages d’erreur et dans le journal, les valeurs entre guillemets, les e-mails, la plupart des jetons, les adresses IP et les longs nombres le sont aussi. Un nom sans guillemets reste visible, sauf si vous <a href="/fr/docs/configuration/#paquets">masquez tout le message</a>.'
      },
      {
        name: 'Quand Veille est arrêtée',
        text: 'Le paquet n’attend pas Veille. Votre application continue de fonctionner, et le tableau de bord indique ensuite combien d’événements ont été perdus.'
      },
      {
        name: 'Alertes',
        text: 'Veille <a href="/fr/docs/alerts/">vous alerte par webhook ou par e-mail</a> quand une nouvelle erreur apparaît, que le planificateur s’arrête ou que les requêtes n’arrivent plus. Il n’y a aucun seuil à régler.'
      },
      {
        name: 'Réglages',
        text: 'Tous les réglages sont facultatifs. <a href="/fr/docs/configuration/">Des variables d’environnement</a> changent la durée de conservation, le taux d’échantillonnage, le masquage et d’autres choses encore.'
      },
      {
        name: 'Taille et sauvegarde',
        text: 'Veille est un seul programme d’environ 14 Mo. Pour la sauvegarder, arrêtez-la et copiez un dossier.'
      },
      {
        name: 'Données',
        text: 'Elles restent sur votre serveur, sauf ce que vous choisissez d’envoyer : les alertes, ce que lit un assistant de code et les issues que vous créez. Vous pouvez <a href="/fr/docs/network/#ouvrir-le-tableau-de-bord-depuis-un-autre-ordinateur">ouvrir le tableau de bord depuis votre ordinateur ou votre téléphone</a> sans nom de domaine.'
      }
    ]
  },
  frameworks: {
    title: 'Frameworks pris en charge',
    needs: {
      laravel: 'Laravel 13.17 et PHP 8.4, ou plus récents',
      go: 'Laravel for Go 0.5 ou plus récent',
      rust: 'Laravel for Rust 0.5, 0.6 ou 0.7',
      symfony: 'Symfony 7.4 et PHP 8.4, ou plus récents'
    },
    platforms:
      'Veille tourne <a href="/fr/docs/docker/">avec Docker</a>, <a href="/fr/docs/kubernetes/">dans Kubernetes</a>, <a href="/fr/docs/installation/#le-programme-seul">seule</a> ou, pour une application PHP, avec une commande de <a href="/fr/docs/laravel/">Laravel</a> ou de <a href="/fr/docs/symfony/">Symfony</a>. Elle prend en charge Linux et les Mac à puce Apple.'
  },
  footer: {
    license: `Veille est codée par un agent IA, supervisé par un humain, et <a href="${repository}">open source</a> sous <a href="${repository}/blob/HEAD/LICENSE">licence MIT</a>.`,
    trademark:
      'C’est un projet indépendant, ni affilié à Laravel ou à Symfony, ni approuvé par eux. Laravel est une marque de Laravel Holdings, Inc. Symfony est une marque de Symfony SAS.'
  }
}

export const textsIn = (language: string): typeof en => (language === 'fr' ? fr : en)
