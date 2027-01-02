import {labels, levels} from '../../protocol/v1.json' with {type: 'json'}
import type {EventKind, IssueState} from '#lib/api/schemas.ts'
import {schedule, visits, type Rhythm} from './rhythm.ts'
import {DAY, HOUR, MINUTE} from './time.ts'

// Four imaginary applications. The lists, the charts, the issues and the traces are all computed from what is here.
// The names under .example belong to nobody.

/** What an entry does: a query, an outgoing request or a line of log. */
export interface Detail {
  kind: 'query' | 'http' | 'log'
  label: string
  /** In milliseconds, from the start of its entry. */
  after: number
  ms: number
  /** How many times in a row. */
  times: number
  status: number
  /** The line of the application that repeats it. */
  line: string
}

interface Failure {
  /** One run out of how many. */
  oneIn: number
  /** In days before now. */
  since: number
  until?: number
  status?: number
  error?: {name: string; message: string; stack: string}
  /** What a run that fails does, in place of the rest. */
  details: Detail[]
}

export interface Entry {
  kind: Exclude<EventKind, Detail['kind']>
  label: string
  /** Its own rhythm, or the request that queues it each time and how long the job then waits, in milliseconds. */
  when: Rhythm | {after: string; wait: number}
  /** A usual duration, in milliseconds. */
  ms: number
  details: Detail[]
  status?: number
  /** The 4xx answers: one out of how many, by status. */
  refused?: Record<string, number>
  failure?: Failure
  queue?: string
  /** Its visitors are known: Veille counts them. */
  signedIn?: boolean
  /** The scheduler was stopped when it had to run for the last time. */
  missed?: boolean
  /** Where its issue stands. An issue is new and to do, unless this says otherwise. */
  issue?: {state?: IssueState; reopened?: boolean}
}

export interface Application {
  name: string
  servers: string[]
  /** The version of today, and the one before. */
  releases: [string, string]
  /** It sends its whole log, which its package does only when asked. */
  logs?: boolean
  entries: Entry[]
}

const detail = (kind: Detail['kind'], label: string, after: number, ms: number, more: Partial<Detail>): Detail => ({
  kind,
  label,
  after,
  ms,
  times: 1,
  status: 200,
  line: '',
  ...more
})
const query = (after: number, ms: number, sql: string, more: Partial<Detail> = {}) =>
  detail('query', sql, after, ms, more)
const call = (after: number, ms: number, host: string, status = 200) => detail('http', host, after, ms, {status})
export const log = (after: number, level: keyof typeof levels, text: string): Detail =>
  detail('log', text, after, 0, {status: levels[level]})

const stack = (...lines: string[]) => lines.join('\n')
const FRAMEWORK = 'vendor/laravel/framework/src/Illuminate'

/** Orders have a number, which this stands for in the lines of the log. */
export const ORDER = '{order}'
const paymentStarted = log(16, 'info', `Order ${ORDER}: payment started`)
const reservationAsked = log(10, 'info', `Order ${ORDER}: reservation asked`)

// What a run that fails still does is written once: two texts would make two lines in the list of the queries.
const session = query(1, 0.6, 'select * from "sessions" where "id" = ? limit ?')
const user = query(2, 0.5, 'select * from "users" where "id" = ? limit ?')
const cart = query(4, 0.9, 'select * from "cart_items" where "cart_id" = ?')
const newOrder = query(
  9,
  3,
  'insert into "orders" ("user_id", "total", "status", "updated_at", "created_at") values (?)'
)
const orders = query(6, 4, 'select * from "orders" where "orders"."user_id" = ? order by "created_at" desc limit ?')
const orderedBooks = query(13, 3, 'select * from "books" where "books"."id" in (?)')
const order = query(3, 1.1, 'select * from "orders" where "orders"."id" = ? limit ?')
const orderLines = query(7, 1.6, 'select * from "order_lines" where "order_lines"."order_id" = ?')
const newPayment = query(0.5, 1.4, 'insert into payments (order_id, amount, state) values (?)')
const lockedPayment = query(0.6, 0.9, 'select * from payments where id = ? for update')
const ticket = query(
  2,
  0.9,
  'SELECT t0.id AS id_1, t0.subject AS subject_2, t0.state AS state_3, t0.agent_id AS agent_id_4 FROM ticket t0 WHERE t0.id = ?'
)
const agent = query(
  1.2,
  0.5,
  'SELECT t0.id AS id_1, t0.email AS email_2, t0.name AS name_3 FROM agent t0 WHERE t0.id = ?'
)
const replies = query(
  5,
  2.4,
  'SELECT t0.id AS id_1, t0.body AS body_2, t0.sent_at AS sent_at_3 FROM reply t0 WHERE t0.ticket_id = ? ORDER BY t0.sent_at ASC'
)
const fileReceived = log(6, 'info', 'File received')
const shipment = query(0.7, 1.3, 'select * from shipments where id = ?')
const reservation = query(1, 1.2, 'select * from reservations where id = ?')

const bookshop: Application = {
  name: 'Bookshop',
  servers: ['web-1', 'web-2'],
  releases: ['9e0d311', '4f1cab2'],
  logs: true,
  entries: [
    {
      kind: 'request',
      label: 'GET /',
      when: visits(82_000, 1),
      ms: 34,
      details: [
        session,
        query(6, 4, 'select * from "books" where "featured" = ? order by "published_at" desc limit ?'),
        query(12, 2, 'select * from "authors" where "authors"."id" in (?)')
      ]
    },
    {
      kind: 'request',
      label: 'GET /books/{book}',
      when: visits(118_000, 2),
      ms: 42,
      details: [
        session,
        query(5, 1.2, 'select * from "books" where "slug" = ? limit ?'),
        query(8, 0.8, 'select * from "authors" where "authors"."id" = ? limit ?'),
        query(11, 6, 'select * from "reviews" where "reviews"."book_id" = ? order by "created_at" desc limit ?')
      ],
      refused: {404: 60}
    },
    {
      kind: 'request',
      label: 'GET /search',
      when: visits(31_000, 3),
      ms: 240,
      details: [
        session,
        query(9, 172, 'select * from "books" where "title" like ? or "summary" like ? order by "sales" desc limit ?'),
        query(186, 31, 'select count(*) as aggregate from "books" where "title" like ? or "summary" like ?')
      ],
      refused: {422: 210}
    },
    {
      kind: 'request',
      label: 'GET /authors/{author}',
      when: visits(14_000, 4),
      ms: 118,
      details: [
        session,
        query(5, 0.8, 'select * from "authors" where "slug" = ? limit ?'),
        query(8, 3, 'select * from "books" where "books"."author_id" = ? order by "published_at" desc'),
        query(14, 3, 'select * from "covers" where "covers"."book_id" = ? limit ?', {
          times: 24,
          line: 'app/Http/Resources/BookResource.php:21'
        })
      ]
    },
    {
      kind: 'request',
      label: 'POST /cart',
      when: visits(9_400, 5),
      ms: 58,
      details: [
        session,
        query(6, 1.2, 'select * from "books" where "slug" = ? limit ?'),
        query(11, 2.4, 'insert into "cart_items" ("cart_id", "book_id", "quantity") values (?)')
      ],
      refused: {422: 35, 419: 120}
    },
    {
      kind: 'request',
      label: 'POST /checkout',
      signedIn: true,
      when: visits(2_600, 6),
      ms: 610,
      details: [
        session,
        user,
        cart,
        newOrder,
        paymentStarted,
        call(18, 520, 'payments.example'),
        log(541, 'info', `Order ${ORDER}: paid`),
        query(545, 2, 'update "orders" set "status" = ?, "updated_at" = ? where "id" = ?'),
        query(552, 2, 'insert into "jobs" ("queue", "attempts", "reserved_at", "available_at", "payload") values (?)', {
          times: 2
        })
      ],
      refused: {422: 24},
      failure: {
        oneIn: 40,
        since: 0.14,
        status: 502,
        details: [
          session,
          user,
          cart,
          newOrder,
          paymentStarted,
          call(18, 540, 'payments.example', 503),
          log(560, 'warning', `Order ${ORDER}: the payment service is busy, it stays open`),
          query(566, 2, 'update "orders" set "status" = ?, "updated_at" = ? where "id" = ?')
        ]
      }
    },
    {
      kind: 'request',
      label: 'GET /account/orders',
      signedIn: true,
      when: visits(6_100, 7),
      ms: 74,
      details: [session, user, orders, orderedBooks],
      issue: {reopened: true},
      failure: {
        oneIn: 180,
        since: 2.2,
        error: {
          name: 'ErrorException',
          message: 'Attempt to read property ? on null',
          stack: stack(
            'app/Http/Resources/OrderLineResource.php:18',
            `${FRAMEWORK}/Http/Resources/Json/JsonResource.php:128 App\\Http\\Resources\\OrderLineResource->toArray`,
            `${FRAMEWORK}/Collections/Traits/EnumeratesValues.php:1036 Illuminate\\Http\\Resources\\Json\\JsonResource->resolve`,
            'app/Http/Controllers/AccountController.php:42 Illuminate\\Support\\Collection->map',
            `${FRAMEWORK}/Routing/ControllerDispatcher.php:46 App\\Http\\Controllers\\AccountController->orders`,
            `${FRAMEWORK}/Routing/Route.php:265 Illuminate\\Routing\\ControllerDispatcher->dispatch`
          )
        },
        details: [
          session,
          user,
          orders,
          orderedBooks,
          log(18, 'notice', 'A book of this order is no longer in the catalog')
        ]
      }
    },
    {
      kind: 'request',
      label: 'GET /account/invoices/{invoice}',
      signedIn: true,
      when: visits(720, 8),
      ms: 1_900,
      details: [
        session,
        user,
        query(6, 2, 'select * from "invoices" where "id" = ? limit ?'),
        query(11, 3, 'select * from "invoice_lines" where "invoice_lines"."invoice_id" = ?'),
        call(1_720, 130, 'files.example')
      ],
      refused: {403: 90}
    },
    {
      kind: 'request',
      label: 'POST /login',
      when: visits(3_300, 9),
      ms: 265,
      details: [
        session,
        query(4, 0.9, 'select * from "users" where "email" = ? limit ?'),
        query(252, 1.4, 'update "users" set "last_login_at" = ? where "id" = ?'),
        log(256, 'info', 'A customer signed in')
      ],
      refused: {422: 9}
    },
    {
      kind: 'request',
      label: labels.unmatched_route,
      when: visits(7_800, 10),
      ms: 6,
      status: 404,
      details: [],
      refused: {404: 1}
    },
    {
      kind: 'job',
      label: 'App\\Jobs\\SendOrderConfirmation',
      when: {after: 'POST /checkout', wait: 180},
      queue: 'mail',
      ms: 310,
      details: [
        order,
        query(6, 0.5, 'select * from "users" where "id" = ? limit ?'),
        call(24, 270, 'mail.example', 202),
        log(296, 'info', `Order ${ORDER}: confirmation sent`)
      ]
    },
    {
      kind: 'job',
      label: 'App\\Jobs\\ReserveStock',
      when: {after: 'POST /checkout', wait: 40},
      queue: 'default',
      ms: 82,
      details: [order, orderLines, reservationAsked, call(12, 58, 'warehouse.example', 201)],
      failure: {
        oneIn: 95,
        since: 5.4,
        error: {
          name: 'App\\Exceptions\\OutOfStock',
          message: 'The last copy was sold during the payment',
          stack: stack(
            'app/Jobs/ReserveStock.php:37',
            `${FRAMEWORK}/Container/BoundMethod.php:36 App\\Jobs\\ReserveStock->handle`,
            `${FRAMEWORK}/Container/Util.php:43 Illuminate\\Container\\BoundMethod::{closure}`,
            `${FRAMEWORK}/Bus/Dispatcher.php:128 Illuminate\\Container\\Container->call`,
            `${FRAMEWORK}/Queue/CallQueuedHandler.php:134 Illuminate\\Bus\\Dispatcher->dispatchNow`
          )
        },
        details: [
          order,
          orderLines,
          reservationAsked,
          call(12, 58, 'warehouse.example', 409),
          log(72, 'warning', `Order ${ORDER}: no copy left`)
        ]
      }
    },
    {
      kind: 'task',
      label: 'artisan catalog:import',
      when: schedule(HOUR, 20 * MINUTE),
      ms: 38_000,
      details: [
        log(20, 'info', 'Catalog import started'),
        call(40, 2_900, 'publishers.example'),
        query(
          3_100,
          190,
          'insert into "books" ("isbn", "title", "price", "updated_at") values (?) on conflict do update',
          {
            times: 180,
            line: 'app/Console/Commands/ImportCatalog.php:58'
          }
        ),
        log(37_400, 'notice', 'Books without a price were left out'),
        log(37_600, 'info', 'Catalog import finished')
      ],
      issue: {state: 'ignored'}
    },
    {
      kind: 'task',
      label: 'artisan carts:prune',
      when: schedule(10 * MINUTE),
      ms: 420,
      details: [query(12, 390, 'delete from "carts" where "updated_at" < ?'), log(410, 'info', 'Old carts deleted')],
      issue: {state: 'resolved'},
      failure: {
        oneIn: 6,
        since: 9.3,
        until: 6.1,
        error: {
          name: 'Illuminate\\Database\\QueryException',
          message: 'SQLSTATE[40P01]: Deadlock detected: 7 ERROR: deadlock detected',
          stack: stack(
            `${FRAMEWORK}/Database/Connection.php:838`,
            `${FRAMEWORK}/Database/Connection.php:794 Illuminate\\Database\\Connection->runQueryCallback`,
            `${FRAMEWORK}/Database/Query/Builder.php:4115 Illuminate\\Database\\Connection->delete`,
            'app/Console/Commands/PruneCarts.php:24 Illuminate\\Database\\Eloquent\\Builder->delete',
            `${FRAMEWORK}/Container/BoundMethod.php:36 App\\Console\\Commands\\PruneCarts->handle`
          )
        },
        details: [query(12, 390, 'delete from "carts" where "updated_at" < ?', {status: 500})]
      }
    },
    {
      kind: 'task',
      label: 'artisan reports:send',
      // Between two runs of the other tasks, which were not missed.
      when: schedule(DAY, 3 * HOUR + 5 * MINUTE),
      ms: 5_200,
      details: [
        query(20, 3_400, 'select date("created_at") as "day", sum("total") as "total" from "orders" group by "day"'),
        call(4_700, 380, 'mail.example', 202)
      ],
      missed: true
    }
  ]
}

const warehouse: Application = {
  name: 'Warehouse',
  servers: ['stock-1'],
  releases: ['b27c90e', 'a1180f4'],
  entries: [
    {
      kind: 'request',
      label: 'GET /api/stock/{isbn}',
      when: visits(64_000, 11),
      ms: 3.2,
      details: [query(0.6, 1.1, 'select isbn, copies from stock where isbn = ?')],
      refused: {404: 300}
    },
    {
      kind: 'request',
      label: 'POST /api/reservations',
      when: visits(2_600, 12),
      ms: 14,
      details: [
        query(0.8, 2.1, 'update stock set copies = copies - ? where isbn = ? and copies >= ?'),
        query(4, 1.7, 'insert into reservations (order_id, isbn, copies) values (?)'),
        query(7, 1.2, 'insert into "jobs" ("attempts", "available_at", "created_at", "payload", "queue") values (?)')
      ],
      refused: {409: 95}
    },
    {
      kind: 'request',
      label: 'GET /api/shipments',
      when: visits(4_800, 13),
      ms: 46,
      details: [
        query(0.7, 3, 'select * from shipments where status = ? order by created_at limit ?'),
        query(5, 1.1, 'select * from addresses where shipment_id = ?', {times: 30, line: 'app/shipments/list.go:44'})
      ]
    },
    {
      kind: 'request',
      label: 'GET /api/shipments/{shipment}',
      when: visits(11_000, 14),
      ms: 5,
      details: [shipment],
      failure: {
        oneIn: 700,
        since: 1.3,
        error: {
          name: '*web.PanicError',
          message: 'panic: runtime error: invalid memory address or nil pointer dereference',
          stack: stack(
            'app/shipments/show.go:31',
            'vendor/go.laravel.com/routing/table.go:256 shipments.Show',
            'vendor/go.laravel.com/web/web.go:83 routing.(*Route).pipeline.{closure}',
            'vendor/go.laravel.com/web/web.go:66 web.Handler.Respond'
          )
        },
        details: [shipment, log(2.4, 'warning', 'This shipment has no carrier yet')]
      }
    },
    {
      kind: 'job',
      label: 'warehouse/app/labels.Print',
      when: {after: 'POST /api/reservations', wait: 25},
      queue: 'labels',
      ms: 190,
      details: [reservation, call(6, 170, 'carrier.example', 201)],
      issue: {state: 'resolved'},
      failure: {
        oneIn: 14,
        since: 4.6,
        until: 3.2,
        error: {
          name: '*errors.errorString',
          message: 'the carrier refused the address',
          stack: stack('app/labels/print.go:27', '[internal] labels.Print.Handle')
        },
        details: [reservation, call(6, 90, 'carrier.example', 422)]
      }
    },
    {
      kind: 'task',
      label: 'stock:count',
      when: schedule(15 * MINUTE),
      ms: 880,
      details: [query(4, 840, 'select isbn, sum(copies) from movements group by isbn')]
    }
  ]
}

const payments: Application = {
  name: 'Payments',
  servers: ['pay-1', 'pay-2'],
  releases: ['1.8.0', '1.7.2'],
  entries: [
    {
      kind: 'request',
      label: 'POST /payments',
      when: visits(2_600, 15),
      ms: 410,
      details: [
        newPayment,
        call(3, 390, 'bank.example', 201),
        query(398, 1.1, 'update payments set state = ? where id = ?')
      ],
      refused: {422: 70},
      failure: {
        oneIn: 40,
        since: 0.14,
        status: 503,
        details: [
          newPayment,
          log(2, 'info', 'Bank called'),
          call(3, 400, 'bank.example', 599),
          log(405, 'warning', 'The bank does not answer')
        ]
      }
    },
    {
      kind: 'request',
      label: 'GET /payments/{payment}',
      when: visits(9_200, 16),
      ms: 2.1,
      details: [query(0.4, 0.9, 'select * from payments where id = ?')],
      refused: {404: 400}
    },
    {
      kind: 'request',
      label: 'POST /webhooks/bank',
      when: visits(2_550, 17),
      ms: 4,
      details: [
        query(0.5, 0.9, 'select * from payments where bank_reference = ?'),
        query(2, 1.1, 'insert into jobs (queue, payload, attempts, available_at, created_at) values (?)')
      ],
      refused: {401: 500}
    },
    {
      kind: 'job',
      label: 'payments::jobs::SettlePayment',
      when: {after: 'POST /webhooks/bank', wait: 12},
      queue: 'settlements',
      ms: 28,
      details: [lockedPayment, query(3, 1.3, 'update payments set state = ?, settled_at = ? where id = ?')],
      failure: {
        oneIn: 320,
        since: 3.7,
        error: {
          name: 'laravel::error::Message',
          message: 'the settled amount differs from the payment',
          stack: stack(
            'src/jobs/settle_payment.rs:41',
            'vendor/laravel-rust-queue-0.5.0/src/queue/job.rs:416 <payments::jobs::SettlePayment as laravel::queue::job::Job>::handle',
            '[internal] laravel::queue::job::run::<payments::jobs::SettlePayment>'
          )
        },
        details: [lockedPayment, log(2, 'info', 'Settlement received')]
      }
    },
    {
      kind: 'task',
      label: 'payments:reconcile',
      when: schedule(HOUR, 5 * MINUTE),
      ms: 2_600,
      details: [
        call(8, 1_900, 'bank.example'),
        query(1_950, 610, 'select * from payments where settled_at >= ? and reconciled_at is null')
      ]
    }
  ]
}

const KERNEL = 'vendor/symfony/http-kernel'

const support: Application = {
  name: 'Support',
  servers: ['help-1'],
  releases: ['2.14.0', '2.13.3'],
  entries: [
    {
      kind: 'request',
      label: 'GET /tickets',
      signedIn: true,
      when: visits(5_200, 18),
      ms: 48,
      details: [
        agent,
        query(
          4,
          7,
          'SELECT t0_.id AS id_0, t0_.subject AS subject_1, t0_.state AS state_2 FROM ticket t0_ WHERE t0_.state = ? ORDER BY t0_.updated_at DESC LIMIT ?'
        )
      ]
    },
    {
      kind: 'request',
      label: 'GET /tickets/{id}',
      signedIn: true,
      when: visits(8_700, 19),
      ms: 37,
      details: [agent, ticket, replies],
      refused: {404: 240}
    },
    {
      kind: 'request',
      label: 'POST /tickets',
      when: visits(1_300, 20),
      ms: 66,
      details: [
        query(3, 1.8, 'INSERT INTO ticket (subject, body, state, customer_id, created_at) VALUES (?)'),
        query(8, 1.3, 'INSERT INTO messenger_messages (body, headers, queue_name, created_at, available_at) VALUES(?)')
      ],
      refused: {422: 18}
    },
    {
      kind: 'request',
      label: 'POST /tickets/{id}/replies',
      signedIn: true,
      when: visits(3_900, 21),
      ms: 92,
      details: [
        agent,
        ticket,
        query(9, 1.6, 'INSERT INTO reply (ticket_id, agent_id, body, sent_at) VALUES (?)'),
        call(14, 61, 'mail.example', 202)
      ],
      failure: {
        oneIn: 260,
        since: 1.8,
        error: {
          name: 'App\\Exception\\TicketClosed',
          message: 'This ticket was closed while the reply was written',
          stack: stack(
            'src/Entity/Ticket.php:118',
            'src/Controller/ReplyController.php:41 App\\Entity\\Ticket->reply',
            `${KERNEL}/HttpKernel.php:195 App\\Controller\\ReplyController->create`,
            `${KERNEL}/HttpKernel.php:77 Symfony\\Component\\HttpKernel\\HttpKernel->handleRaw`,
            `${KERNEL}/Kernel.php:216 Symfony\\Component\\HttpKernel\\HttpKernel->handle`,
            'vendor/symfony/runtime/Runner/Symfony/HttpKernelRunner.php:34 Symfony\\Component\\HttpKernel\\Kernel->handle'
          )
        },
        details: [agent, ticket]
      }
    },
    {
      kind: 'request',
      label: 'POST /tickets/{id}/files',
      signedIn: true,
      when: visits(640, 22),
      ms: 310,
      details: [
        agent,
        ticket,
        fileReceived,
        call(8, 240, 'antivirus.example'),
        query(262, 1.5, 'INSERT INTO file (ticket_id, name, size) VALUES (?)')
      ],
      failure: {
        oneIn: 45,
        since: 0.6,
        status: 503,
        // Written to the log, without an exception.
        error: {
          name: 'Log::critical',
          message: 'No file can be checked: the antivirus does not answer',
          stack: stack(
            'src/Service/Antivirus.php:37',
            'src/Controller/FileController.php:29 App\\Service\\Antivirus->check',
            `${KERNEL}/HttpKernel.php:195 App\\Controller\\FileController->upload`
          )
        },
        details: [agent, ticket, fileReceived, call(8, 290, 'antivirus.example', 599)]
      }
    },
    {
      kind: 'request',
      label: 'GET /agents',
      signedIn: true,
      when: visits(410, 23),
      ms: 71,
      details: [
        agent,
        query(3, 1.1, 'SELECT a0_.id AS id_0, a0_.name AS name_1 FROM agent a0_ ORDER BY a0_.name ASC'),
        query(6, 2.2, 'SELECT COUNT(t0_.id) AS sclr_0 FROM ticket t0_ WHERE t0_.agent_id = ? AND t0_.state = ?', {
          times: 17,
          line: 'src/Controller/AgentController.php:26'
        })
      ]
    },
    {
      kind: 'job',
      label: 'App\\Message\\AssignTicket',
      when: {after: 'POST /tickets', wait: 90},
      queue: 'async',
      ms: 130,
      details: [ticket, query(4, 1.2, 'UPDATE ticket SET agent_id = ? WHERE id = ?'), call(9, 110, 'mail.example', 202)]
    },
    {
      kind: 'task',
      label: 'App\\Message\\ReadMailbox',
      when: schedule(5 * MINUTE),
      ms: 740,
      details: [call(5, 690, 'mail.example')]
    },
    {
      kind: 'task',
      label: 'App\\Message\\CloseOldTickets',
      when: schedule(DAY, 2 * HOUR),
      ms: 1_100,
      details: [query(3, 1_060, 'UPDATE ticket SET state = ? WHERE state = ? AND updated_at < ?')]
    }
  ]
}

export const applications: Application[] = [bookshop, warehouse, payments, support]
