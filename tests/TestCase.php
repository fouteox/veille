<?php

declare(strict_types=1);

namespace Veille\Tests;

use Illuminate\Database\Schema\Blueprint;
use Illuminate\Filesystem\Filesystem;
use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\Schema;
use Illuminate\Support\Str;
use Illuminate\Testing\TestResponse;
use Orchestra\Testbench\Concerns\WithWorkbench;
use Orchestra\Testbench\TestCase as Testbench;
use Override;
use Symfony\Component\HttpFoundation\Response;
use Veille\Recorders\EntryTracker;
use Veille\Tests\Support\Directory;
use Veille\Tests\Support\Frames;
use Veille\Tests\Support\Listener;

use function Orchestra\Testbench\package_path;

/** An application in the process of the test, that sends to a Veille held by the test. */
abstract class TestCase extends Testbench
{
    use WithWorkbench;

    public private(set) string $directory;

    public private(set) Listener $veille;

    #[Override]
    protected function setUp(): void
    {
        $this->directory = Directory::temporary();
        $this->veille = new Listener("$this->directory/events.sock");
        parent::setUp();
        Schema::create('users', static function (Blueprint $table): void {
            $table->id();
            $table->string('name');
            $table->string('email');
        });
    }

    #[Override]
    protected function tearDown(): void
    {
        parent::tearDown();
        $this->veille->stop();
        new Filesystem()->deleteDirectory($this->directory);
    }

    #[Override]
    protected function defineEnvironment($app): void
    {
        // The files of the tests and of Laravel are then those of the application.
        $app->setBasePath(package_path());
        $app->useStoragePath("$this->directory/storage");
        config(['veille.socket' => "$this->directory/events.sock", 'logging.default' => 'null']);
    }

    /**
     * A JSON request, until the end of what follows its response.
     *
     * @param  array<string, string>  $server
     * @return TestResponse<Response>
     */
    public function visit(string $uri, array $server = []): TestResponse
    {
        $response = $this->call('GET', $uri, server: ['HTTP_ACCEPT' => 'application/json', ...$server]);
        app(EntryTracker::class)->closeFollowUp();

        return $response;
    }

    /** @return array{int, string} exit code and output of an Artisan command, on a single line */
    public function command(string $command): array
    {
        return [Artisan::call($command), Str::squish(Artisan::output())];
    }

    public function frames(): Frames
    {
        return $this->veille->frames();
    }
}
