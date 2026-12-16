<?php
declare(strict_types=1);

use App\Models\User;
use Illuminate\Support\Facades\Hash;
use Tests\Concerns\{InteractsWithAuthentication,InteractsWithBaseUsers,InteractsWithPlatformStaff,InteractsWithBrowserAuth,InteractsWithBrowserRoles};

$base=realpath((string)getenv('FLESIP_TEST_BACKEND'));
if (!$base || !is_file($base.'/artisan') || getenv('APP_ENV')!=='testing') throw new RuntimeException('Expected isolated Flesip test tree');
chdir($base);
putenv('PEST_BACKEND_URL_FILE='.dirname(getenv('FLESIP_TEST_PGDATA')).'/backend-url.txt');
require $base.'/vendor/autoload.php';
require dirname(getenv('FLESIP_TEST_PGDATA')).'/role-helpers.php';

final class FlesipBrowserCase extends Tests\TestCase
{
    // Translated fixture callbacks run outside the Laravel test case scope.
    public function mock($abstract, ?Closure $mock = null)
    {
        return parent::mock(...func_get_args());
    }

    public function swap($abstract, $instance)
    {
        return parent::swap($abstract,$instance);
    }

    public function instance($abstract, $instance)
    {
        return parent::instance($abstract,$instance);
    }

    use InteractsWithAuthentication, InteractsWithPlatformStaff, InteractsWithBrowserAuth;
    use Tests\Support\Traits\ArrangesRemittanceScenario {
        entitlePlanWithModule as public;
        remittanceActivateDirectDebitFlagFor as public;
        remittanceCreateCollectableInvoiceFor as public;
        remittanceCreateCollectingPaymentMethodFor as public;
    }
    use Tests\Support\Traits\PreparesVeriFactuTestData {
        enableSignedVeriFactuOnCompany as public;
        fakeVeriFactuAeatCensus as public;
        seedVeriFactuXsdSchemasOnFakeDisk as public;
    }
    use InteractsWithBrowserRoles {
        fabricateBrowserCompanyOwner as public;
        browsingAsGuest as public;
    }
    use InteractsWithBaseUsers {
        companyOf as public;
        acquireModuleExtraForEntity as public;
        advisorOf as public;
        userOfFicha as public;
        fabricateCompanyOwner as public;
        fabricateCompanyEmployee as public;
        fabricateAdvisorOwner as public;
        fabricateAdmin as public;
    }

    public function bootFixture(): void
    {
        $this->app=$this->createApplication();
        require __DIR__.'/guard.php';
        if (getenv('FLESIP_TEST_ROW')!==false) {
            Illuminate\Support\Facades\Storage::fake('s3');
            require_once __DIR__.'/ExportRequest.php';
            $exports=new ExportRequest(dirname(getenv('LARAVEL_TEST_EFFECTS')));
            Illuminate\Support\Facades\DB::connection()->beforeExecuting($exports->beforeQuery(...));
            require_once __DIR__.'/UserFeatures.php';
            UserFeatures::record(dirname(getenv('LARAVEL_TEST_EFFECTS')));
        }
        if (getenv('FLESIP_TEST_GROUP')==='Projects') releaseProjectModulesForTests();
        if (getenv('FLESIP_TEST_GROUP')==='Invoices' && getenv('FLESIP_TEST_FACE_MODULE')==='1') {
            releaseInvoiceFaceSubmissionModuleForTests();
        }
    }

    // Keep Flesip's fabrication and return shape. Playwright performs the login
    // in the actual frontend after the helper has finished creating the user.
    private function authenticateBrowserRole(User $roleUser, mixed $page): User
    {
        if ($page!==null) throw new RuntimeException('Unexpected PHP browser');
        $roleUser->forceFill(['password'=>Hash::make(getenv('FLESIP_FIXTURE_PASSWORD'))])->save();
        return $roleUser;
    }

    private function fixtureEmail(string $address): bool
    {
        // Original Flesip Browser cases supply literal addresses on this domain.
        // They are only valid inside a newly cloned, disposable test database.
        return str_ends_with($address,'@example.test') ||
            (getenv('FLESIP_TEST_ROW')!==false &&
                (str_ends_with($address,'@test.com') || str_ends_with($address,'.test')));
    }

    public function browserPlatformModel(App\Enums\Permission\PlatformRoleEnum $role, ?string $email): User
    {
        require __DIR__.'/guard.php';
        $email ??= 'browser-platform-staff@test.com';
        if (getenv('FLESIP_PLATFORM_HOST')!=='localhost' || !$this->fixtureEmail($email)) {
            throw new RuntimeException('Expected an isolated platform fixture');
        }
        return $this->fabricatePlatformStaff($role,$email,'Browser Platform Staff');
    }

    public function browserEmployeeModel(App\Models\Company $company, App\Models\SalePoint $branch, ?string $email): User
    {
        $email ??= 'employee-'.bin2hex(random_bytes(12)).'@example.test';
        if (!$this->fixtureEmail($email)) throw new RuntimeException('Expected an isolated employee');
        $employee=$this->fabricateCompanyEmployee($company,$branch);
        $employee->forceFill(['email'=>$email])->save();
        return $employee;
    }

    public function browserFixtureAddress(User $user): string
    {
        require __DIR__.'/guard.php';
        if (!$user->exists || !$this->fixtureEmail($user->email)) {
            throw new RuntimeException('Expected a synthetic fixture model');
        }
        $this->publishBrowserSetup();
        return $this->authenticateBrowserRole($user,null)->email;
    }

    // Existing fixture users and freshly provisioned roles must expose
    // the same beforeEach effects to the independent HTTP application.
    private function publishBrowserSetup(): void
    {
        if (getenv('FLESIP_TEST_ROW')!==false) {
            require_once __DIR__.'/HelperFeatures.php';
            HelperFeatures::publish(dirname(getenv('LARAVEL_TEST_EFFECTS')));
            require_once __DIR__.'/ChatFixture.php';
            ChatFixture::publish(dirname(getenv('LARAVEL_TEST_EFFECTS')));
            if (is_file(dirname(getenv('FLESIP_TEST_PGDATA')).'/http-uploads.php')) {
                require_once __DIR__.'/uploads.php';
                publishBrowserUploads(dirname(getenv('LARAVEL_TEST_EFFECTS')));
            }
        }
    }

    public function browserRoleModel(string $role, ?string $email, array $modules): User|array
    {
        $this->publishBrowserSetup();
        if ($email===null) {
            // The test may have prepared this role before visiting the
            // frontend. Match its default identity inside a disposable row.
            if (getenv('FLESIP_TEST_ROW')!==false) {
                $parameter=new ReflectionParameter([$this,$role],'email');
                $email=$parameter->getDefaultValue();
                if (!is_string($email) || !$this->fixtureEmail($email)) {
                    throw new RuntimeException('Unexpected role fixture default');
                }
            } else {
                $email='case-'.bin2hex(random_bytes(12)).'@example.test';
            }
            $directory=dirname(getenv('LARAVEL_TEST_EFFECTS'));
            if (file_put_contents($directory.'/fixture-email',$email,LOCK_EX)===false) {
                throw new RuntimeException('Cannot share the test address with Chromium');
            }
        }
        if (!$email || !$this->fixtureEmail($email)) throw new RuntimeException('Expected an isolated fixture address');
        return match ($role) {
            'browsingAsCompanyUser', 'browsingAsLawFirmUser', 'browsingAsAdvisor', 'browsingAsTaxi'
                => $this->$role(null,$email,$modules),
            'browsingAsAdmin' => $this->browsingAsAdmin($email),
            'browsingAsAdvisorExport', 'browsingAsAdvisoryFirmExport', 'browsingAsReadOnlyVisitor',
            'browsingAsSingleBranchEmployee', 'browsingAsOwnerWithoutPlanModules' => $this->$role(null,$email),
            default => throw new RuntimeException('Unsupported role fixture'),
        };
    }
}
$fixture=new FlesipBrowserCase('browserCase');
$fixture->bootFixture();
// Project helpers using test()->travelTo() must operate on this same
// disposable TestCase, even when the runner is not the Pest CLI.
if (getenv('FLESIP_TEST_ROW')!==false && getenv('FLESIP_TEST_GROUP')==='Subscription') {
    Pest\TestSuite::getInstance($base,'tests')->test=$fixture;
}
if (getenv('FLESIP_TEST_ROW')!==false && interface_exists(PestRustUnit\BrowserFixtureSync::class)) {
    require_once __DIR__.'/uploads.php';
    require_once __DIR__.'/RegistrationMail.php';
    require_once __DIR__.'/FaceExchange.php';
    require_once __DIR__.'/CensusExchange.php';
    require_once __DIR__.'/TelescopeFixture.php';
    require_once __DIR__.'/NumberingExchange.php';
    $directory=dirname(getenv('LARAVEL_TEST_EFFECTS'));
    PestRustUnit\Registry::$browserSync=new class(
        getenv('FLESIP_TEST_SOURCE')==='tests/Browser/Auth/RegisterAccountTest.php' ? new RegistrationMail($directory) : null,
        new FaceExchange($directory),new NumberingExchange($directory),new CensusExchange($directory),
        getenv('FLESIP_TEST_GROUP')==='PlatformGovernance' ? new TelescopeFixture($directory) : null)
        implements PestRustUnit\BrowserFixtureSync {
        public function __construct(private ?RegistrationMail $registration,private FaceExchange $face,private NumberingExchange $numbering,
            private CensusExchange $census,private ?TelescopeFixture $telescope) {}
        public function beforeService(): void
        {
            $this->registration?->refresh();
            $this->face->beforeService();
            $this->numbering->refresh();
            $this->census->refresh();
        }
        public function afterService(mixed $result): void
        {
            $this->registration?->publish($result);
            $this->face->afterService($result);
            $this->numbering->publish($result);
            $this->census->publish($result);
            $this->telescope?->publish();
            publishBrowserDownloads(dirname(getenv('LARAVEL_TEST_EFFECTS')));
        }
    };
}
return $fixture;
