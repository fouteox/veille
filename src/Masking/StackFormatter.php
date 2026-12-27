<?php

declare(strict_types=1);

namespace Veille\Masking;

use Doctrine\DBAL\Driver\Exception as DriverException;
use Illuminate\Pipeline\Pipeline;
use PDOException;
use Throwable;

/** Writes the calls that led somewhere. Arguments are never read, and paths are relative to the application. */
final readonly class StackFormatter
{
    private const int MAX_BYTES = 8192;

    private const int MAX_LINE = 1024;

    private const int MAX_CAUSES = 5;

    /** Room taken by the line that announces omitted calls. */
    private const int OMISSION_BYTES = 32;

    private const string INTERNAL = '[internal]';

    private const string VIEWS = 'storage/framework/views/';

    /** What Symfony writes from the code: its container, its proxies and the templates of Twig. */
    private const string SYMFONY_CACHE = 'var/cache/';

    private const string TWIG = '~^var/cache/.*/twig/[^/]+/[^/]+\.php\b~';

    /** The scripts that start everything else, which no call says anything about. */
    private const array ENTRY_POINTS = ['public/index.php', 'artisan', 'bin/console'];

    private string $root;

    public function __construct(string $root)
    {
        $this->root = rtrim($root, '/').'/';
    }

    /** Where the exception was thrown, its causes, then the calls. */
    public function exception(Throwable $error): Text
    {
        $first = [$this->thrownAt($error), ...$this->causes($error)];

        return $this->join([...$first, ...array_map($this->call(...), $error->getTrace())], count($first));
    }

    /**
     * Calls without an exception. As with one, the first line is a location, without the function called there.
     *
     * @param  list<array{function: string, line?: int, file?: string, class?: string, type?: string, ...}>  $frames
     */
    public function calls(array $frames): Text
    {
        $location = $frames === [] ? self::INTERNAL : $this->location($frames[0]);

        return $this->join([$location, ...array_map($this->call(...), array_slice($frames, 1))], 1);
    }

    /**
     * The line of the application that led here. Empty when a middleware only passes the request on, null when
     * none of these calls comes from the application.
     *
     * @param  list<array{function: string, line?: int, file?: string, class?: string, ...}>  $frames
     */
    public function callSite(array $frames): ?string
    {
        $vendor = $this->root.'vendor/';
        foreach ($frames as $frame) {
            $file = $frame['file'] ?? '';
            // About ten calls of Laravel come before the application. Skip them fast: a request is waiting.
            if (str_starts_with($file, $vendor)) {
                continue;
            }
            $path = $this->path($file);
            if (! self::inApplication($path) || in_array($path, self::ENTRY_POINTS, true)) {
                continue;
            }
            $passesOn = ($frame['class'] ?? '') === Pipeline::class && str_contains($frame['function'], '{closure');

            return $passesOn ? '' : $path.':'.($frame['line'] ?? 0);
        }

        return null;
    }

    /** A compiled Blade view names its template, but not the line of the template it has reached. Twig gives both. */
    public function template(string $location): string
    {
        // Most calls of a stack are there.
        if (str_starts_with($location, 'vendor/')) {
            return $location;
        }
        if (preg_match(self::TWIG, $location) === 1) {
            return $this->twigTemplate($location);
        }
        if (! str_starts_with($location, self::VIEWS)) {
            return $location;
        }
        $compiled = $this->root.strstr($location, ':', true);
        $named = is_file($compiled) && preg_match('~/\*\*PATH (.+) ENDPATH\*\*/~', (string) file_get_contents($compiled), $match) === 1;

        return $named ? $this->path($match[1]) : $location;
    }

    /** Twig writes the name of the template first, then the line that each part comes from. The folder is its default one. */
    private function twigTemplate(string $location): string
    {
        [$file, $line] = explode(':', $location, 2);
        $compiled = is_file($this->root.$file) ? (string) file_get_contents($this->root.$file) : '';
        if (preg_match('~^/\* (.+) \*/$~m', $compiled, $name) !== 1) {
            return $location;
        }
        $before = implode("\n", array_slice(explode("\n", $compiled), 0, (int) $line));
        $reached = preg_match('~.*^\s*// line (\d+)$~ms', $before, $match) === 1 ? ':'.$match[1] : '';

        return (str_starts_with($name[1], '@') ? '' : 'templates/').$name[1].$reached;
    }

    /** The name of an anonymous class goes on with a null byte and an absolute path. */
    public static function className(string $class): string
    {
        return explode("\0", $class, 2)[0];
    }

    /**
     * An exception thrown again hides where the error comes from. Each cause gives its class, its location and
     * the first call made by the application.
     *
     * @return list<string>
     */
    private function causes(Throwable $error): array
    {
        $lines = [];
        for ($depth = 0; $depth < self::MAX_CAUSES && ($cause = $error->getPrevious()) !== null; $depth++, $error = $cause) {
            // Laravel and Doctrine always wrap the errors of a database in the same places.
            if ($cause instanceof DriverException || ($cause instanceof PDOException && ($error instanceof PDOException || $error instanceof DriverException))) {
                continue;
            }
            $location = $this->thrownAt($cause);
            $lines[] = 'caused by: '.self::className($cause::class).' '.$location;
            $call = self::inApplication($location) ? null : array_find(
                array_map($this->call(...), $cause->getTrace()),
                self::inApplication(...),
            );
            if ($call !== null) {
                $lines[] = 'caused by: '.$call;
            }
        }

        return $lines;
    }

    /** @param array{function: string, line?: int, file?: string, class?: string, type?: string, ...} $frame */
    private function call(array $frame): string
    {
        $function = explode('{closure', $frame['function'], 2);

        return $this->location($frame).' '.self::className($frame['class'] ?? '').($frame['type'] ?? '')
            .$function[0].(isset($function[1]) ? '{closure}' : '');
    }

    private function thrownAt(Throwable $error): string
    {
        return $this->location(['file' => $error->getFile(), 'line' => $error->getLine()]);
    }

    /** @param array{line?: int, file?: string, ...} $frame */
    private function location(array $frame): string
    {
        return isset($frame['file']) ? $this->template($this->path($frame['file']).':'.($frame['line'] ?? 0)) : self::INTERNAL;
    }

    private function path(string $file): string
    {
        // A cached or queued closure is read from a stream whose address is its source code.
        if (str_contains($file, '://') && ! str_starts_with($file, 'phar://')) {
            return '[closure]';
        }

        if ($this->root !== '/' && str_starts_with($file, $this->root)) {
            $path = substr($file, strlen($this->root));

            return str_starts_with($path, self::SYMFONY_CACHE) && preg_match(self::TWIG, $path) !== 1 ? self::external($file) : $path;
        }
        // The releases of an application often share one storage folder, through a link that PHP resolves.
        $view = strstr($file, '/'.self::VIEWS);

        return $view === false ? self::external($file) : substr($view, 1);
    }

    private static function external(string $file): string
    {
        return '[external]/'.basename($file);
    }

    /** Whether a line is in the code of the application, not in its dependencies. */
    private static function inApplication(string $line): bool
    {
        return $line[0] !== '[' && ! str_starts_with($line, 'vendor/');
    }

    /**
     * A stack that is too long loses the calls of the dependencies first, starting with the furthest.
     *
     * @param  list<string>  $lines
     * @param  int  $always  first lines, always kept
     * @return Text truncated when a line of the application is missing
     */
    private function join(array $lines, int $always): Text
    {
        $lines = array_map(static fn (string $line): string => Text::line($line, self::MAX_LINE)->value, $lines);
        $size = array_sum(array_map(strlen(...), $lines)) + count($lines);
        $omitted = [];
        for ($i = count($lines) - 1; $i >= $always && $size > self::MAX_BYTES; $i--) {
            if (! self::inApplication($lines[$i])) {
                $size -= strlen($lines[$i]) + 1;
                $size += isset($omitted[$i + 1]) ? 0 : self::OMISSION_BYTES;
                $omitted[$i] = true;
            }
        }
        $stack = '';
        $run = 0;
        foreach ($lines as $i => $line) {
            if (isset($omitted[$i])) {
                $run++;
                if (isset($omitted[$i + 1])) {
                    continue;
                }
                $line = $run === 1 ? '[1 frame omitted]' : "[$run frames omitted]";
                $run = 0;
            }
            if (strlen($stack) + strlen($line) + 1 > self::MAX_BYTES) {
                return new Text($stack, truncated: true);
            }
            $stack .= ($stack === '' ? '' : "\n").$line;
        }

        return new Text($stack);
    }
}
