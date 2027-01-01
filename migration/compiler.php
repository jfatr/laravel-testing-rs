<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier};
require_once __DIR__.'/browser-setup.php';
require_once __DIR__.'/pest.php';
require_once __DIR__.'/cases.php';
require_once __DIR__.'/audit.php';

require_once __DIR__.'/unit/helpers.php';

require_once __DIR__.'/unit/control.php';

require_once __DIR__.'/unit/fakes.php';

require_once __DIR__.'/unit/objects.php';

require_once __DIR__.'/unit/references.php';
require_once __DIR__.'/unit/native.php';
require_once __DIR__.'/runner/rust-data.php';
use PestRustUnit\RustData;
require_once __DIR__.'/unit/readable.php';
require_once __DIR__.'/unit/testing-api.php';

require_once __DIR__.'/unit/sources.php';
require_once __DIR__.'/unit/packages.php';
require_once __DIR__.'/unit/loaded.php';
require_once __DIR__.'/unit/classes.php';
require_once __DIR__.'/unit/page-rules.php';
require_once __DIR__.'/unit/case-aliases.php';
require_once __DIR__.'/unit/project-methods.php';
require_once __DIR__.'/unit/page-objects.php';
require_once __DIR__.'/unit/page-rewrites.php';
require_once __DIR__.'/unit/datasets.php';
require_once __DIR__.'/unit/json-datasets.php';
require_once __DIR__.'/unit/catalogues.php';

require_once __DIR__.'/unit/inactive.php';

require_once __DIR__.'/unit/architecture.php';

final class PestCompiler
{
    use BrowserRoleBinding;
    private ?BrowserCompiler $browser = null;

    use PestCasePlanning, UnitCatalogues, UnitDatasetExpressions, UnitJsonDatasets, UnitArchitecture, UnitInactive, UnitSources, UnitPackages, UnitPageRules, UnitProjectMethods, UnitPageObjects, UnitReferences, UnitNative, UnitObjects, UnitHelpers, UnitControl, UnitFakes, UnitReadable, UnitTestingApi, UnitLoadedNames, UnitTestClasses;
    private const BUILTIN_CONSTANTS = [
        'PHP_FLOAT_MAX','IMAGETYPE_JPEG','PREG_SPLIT_NO_EMPTY',
        'E_DEPRECATED','FILE_IGNORE_NEW_LINES','FILE_SKIP_EMPTY_LINES','T_ABSTRACT','T_ATTRIBUTE','T_BOOLEAN_AND','T_BOOLEAN_OR','T_CLASS_C','T_COALESCE','T_CONST',
        'T_CONSTANT_ENCAPSED_STRING','T_CURLY_OPEN','T_DEFAULT','T_DNUMBER','T_DOLLAR_OPEN_CURLY_BRACES',
        'T_DOUBLE_ARROW','T_DOUBLE_COLON','T_ELSEIF','T_FINAL','T_FN','T_FUNCTION','T_IF','T_LNUMBER',
        'T_MATCH','T_NULLSAFE_OBJECT_OPERATOR','T_OPEN_TAG','T_PRIVATE','T_PROTECTED','T_PUBLIC','T_RETURN',
        'T_START_HEREDOC','T_STATIC','T_SWITCH','T_THROW','T_USE','T_VARIABLE',
        'OPENSSL_KEYTYPE_RSA','OPENSSL_KEYTYPE_EC','OPENSSL_ALGO_SHA256','OPENSSL_ALGO_SHA1','OPENSSL_CMS_DETACHED','OPENSSL_CMS_BINARY','OPENSSL_ENCODING_DER',
        'IMAGETYPE_JPEG','FILTER_VALIDATE_BOOL','FILTER_VALIDATE_IP','FILTER_FLAG_IPV4','FILTER_FLAG_IPV6','FILTER_FLAG_NO_PRIV_RANGE','FILTER_FLAG_NO_RES_RANGE','PHP_BINARY','GLOB_ONLYDIR','GLOB_BRACE','T_COMMENT','T_WHITESPACE','T_STRING','T_OBJECT_OPERATOR',
        'T_CLASS','T_NEW','T_DOC_COMMENT','T_NAME_QUALIFIED','T_NAME_FULLY_QUALIFIED',
        'PREG_SET_ORDER','PREG_PATTERN_ORDER','PREG_OFFSET_CAPTURE','PREG_UNMATCHED_AS_NULL','SORT_NATURAL',
        'SORT_FLAG_CASE','SORT_LOCALE_STRING','PATHINFO_EXTENSION','PATHINFO_FILENAME','PATHINFO_BASENAME',
        'PATHINFO_DIRNAME','ENT_QUOTES','ENT_HTML5','ENT_XML1',
        'STR_PAD_LEFT','STR_PAD_RIGHT','STR_PAD_BOTH','PHP_QUERY_RFC3986','PHP_QUERY_RFC1738','ARRAY_FILTER_USE_KEY','ARRAY_FILTER_USE_BOTH','PHP_EOL','NAN','INF','CURLE_COULDNT_CONNECT','CURLE_COULDNT_RESOLVE_HOST',
        'CURLE_OPERATION_TIMEDOUT','CURLE_SSL_CACERT','CURLE_SSL_CERTPROBLEM','CURLE_PEER_FAILED_VERIFICATION',
        'COUNT_RECURSIVE','COUNT_NORMAL','PHP_INT_MAX','PHP_INT_MIN','PHP_VERSION_ID','DIRECTORY_SEPARATOR',
                'CURLOPT_RESOLVE','JSON_FORCE_OBJECT','JSON_PRESERVE_ZERO_FRACTION','LIBXML_NOERROR','JSON_THROW_ON_ERROR','JSON_UNESCAPED_UNICODE','JSON_UNESCAPED_SLASHES','JSON_PRETTY_PRINT',
                'PHP_URL_HOST','PHP_URL_PATH','PHP_URL_FRAGMENT','PHP_URL_USER','PHP_URL_PASS','PHP_URL_QUERY','PHP_URL_SCHEME','PHP_URL_PORT','SORT_REGULAR',
                'SORT_NUMERIC','SORT_STRING','SORT_ASC','SORT_DESC'];
    private const PRIVATE_KEY = '/^-----BEGIN (?:RSA |EC )?PRIVATE KEY-----\n/';
    private const ARRAY_CALLBACKS = ['is_callable','mb_strtolower','count','basename','str_getcsv','file_exists','is_file','md5_file','is_string','is_numeric','is_array','is_int','is_bool','is_float',
        'array_values','array_keys','class_basename','serialize','is_null','strval','intval','floatval','trim','strtolower','strtoupper','strlen'];
    private const FUNCTIONS = [
        'array_find','array_find_key','constant','escapeshellarg','openssl_x509_export_to_file','openssl_cms_sign','array_any','array_all','levenshtein','gzcompress','gzuncompress','gzdecode','mb_check_encoding','fileperms','hrtime','gc_collect_cycles','function_exists','strstr','scandir',
        'pack','substr_replace','preg_replace_callback','getimagesizefromstring','get_declared_classes',
        'ord','report','once','class_implements','iterator_count','class_uses','rescue','memory_reset_peak_usage','memory_get_usage','memory_get_peak_usage','getcwd',
        'token_get_all','crc32','e','glob','is_resource','ctype_alpha','ctype_upper','ctype_digit','version_compare',
        'strcmp','chr','date_default_timezone_get','stream_get_wrappers','cache','encrypt','decrypt','abort',
        'array_key_first','is_link','is_writable','array_diff_key','array_intersect','array_chunk','gettype',
        'preg_last_error','preg_last_error_msg','json_last_error','json_last_error_msg','str_word_count',
        'pack','imagecreate','imagefilledrectangle','imagecolorsforindex','imagecreatefromstring','imagecreatetruecolor','imagecolorallocate','imagefill','imagesetpixel','imagecolorat',
        'imagesx','imagesy','imagedestroy','imagesavealpha','imagealphablending','imagecolorallocatealpha','redirect','cookie','asset','to_route','last','head',
        'bcmod','bcrypt','bcadd','bcsub','bcmul','bcdiv','bccomp','intdiv','session','iterator_to_array','is_subclass_of',
        'trans_choice','serialize','getmypid','class_uses_recursive','trait_uses_recursive',
        'ini_get','simplexml_load_string','libxml_use_internal_errors','libxml_get_errors','libxml_clear_errors',
        'array_flip','array_intersect_key','get_class_methods','get_parent_class',
        'is_a','enum_exists','trait_exists','interface_exists','is_finite','is_nan','is_infinite',
        'tenancy','filament','tap','event','response','request','view','str','dispatch_sync','trans','url','validator',
        'preg_quote','preg_split','array_fill_keys','array_search','array_merge_recursive',
        'array_intersect_assoc','array_diff_assoc','array_count_values','array_product','array_is_list',
        'mt_rand','mt_srand','unpack','filled','array_rand','array_pad','pathinfo','basename','dirname','realpath','is_file','is_dir','file_exists',
        'filesize','is_readable','strtr','htmlspecialchars','html_entity_decode','strip_tags','str_getcsv',
        'strrpos','strpos','stripos','strrchr','mb_strpos','mb_strcut','mb_convert_case','mb_convert_encoding',
        'is_scalar','is_object','is_callable','is_iterable','is_countable','class_exists','method_exists',
        'property_exists','get_class','get_debug_type','get_object_vars','date','strtotime',
        'memory_get_usage','hrtime','mb_check_encoding','ob_get_level','memory_reset_peak_usage','memory_get_peak_usage','getrusage','gethostname','value','activity','getimagesizefromstring','microtime','sqrt','pow','fmod','log10','array_change_key_case','chunk_split','wordwrap','nl2br',
        'app','now','today','config','route','collect','auth','resolve','tenant','fake','optional','filter_var','sha1_file','key','blank','gzencode','is_executable','stream_get_meta_data','logger','data_get','__',
        'str_repeat','mb_strlen','strlen','count','trim','strtolower','strtoupper','array_values','array_keys',
        'array_merge','array_column','array_unique','array_diff','str_contains','str_starts_with','str_ends_with',
        'str_replace','json_encode','json_decode','is_array','is_string','in_array','implode','sprintf','range',
        'http_build_query','rawurlencode','urlencode','urldecode','rawurldecode','bin2hex','hex2bin',
        'random_bytes','random_int','base64_encode','base64_decode','hash','hash_hmac','hash_equals',
        'md5','sha1','base_path','app_path','storage_path','lang_path','resource_path','public_path','database_path',
        'array_last','array_first','strrev','hexdec','str_pad','substr_count','array_fill',
        'parse_url','array_filter','is_numeric','is_null','is_int','is_bool','is_float','array_key_last',
        'array_combine','array_reverse','array_sum','array_replace','array_replace_recursive',
        'str_split','mb_str_split','explode','ltrim','rtrim','mb_strtolower','mb_strtoupper','mb_substr','ucwords','lcfirst',
        'number_format','intval','floatval','strval','ceil','floor','time','sys_get_temp_dir','array_map','strtok','round','substr','ucfirst','uniqid','array_slice','abs','max','min','array_key_exists','class_basename',
    ];
    private string $caseName = '';
    private array $snapshots = ['',0,0,'']; // file, those of the file so far, those before this case, the case
    private array $constants = [];
    private bool $hasTemporaryFile = false;
    private bool $privateTemp = false;
    private bool $testingLinks = false;
    private array $browserSources=[];
    private bool $browserPage = false;
    private bool $fakeDisk = false;
    private array $required = [];
    private array $variables = [];
    private array $bindings = [];
    private array $imports = [];
    private array $lines = [];
    private int $calls = 0;
    private bool $usesHelperCells = false;
    private int $checks = 0;
    private int $subjects = 0;
    private bool $namespaced = false;
    private bool $context = false;
    private bool $freshApplication = false;
    private bool $inTemporaryWriter = false;
    private bool $strict = false;
    private bool $readsTokens = false;
    private array $enumCaseValues = [];
    private ?array $enumNames = null;
    private array $reflectionWrappers=[];
    private array $literalMethods = [];

    private function pendingArtisan(E $x): bool
    {
        return $x instanceof E\MethodCall && $x->name instanceof Identifier && (string)$x->name==='artisan' &&
            (($x->var instanceof E\Variable && $x->var->name==='this') ||
             (called($x->var,['test']) && !$x->var->args));
    }

    private function name(Name $class, bool $type = false): string
    {
        $parts = $class->getParts();
        $first = strtolower($parts[0]);
        must(!$class->isRelative() && !in_array($first,['self','parent','static'],true),$class,'relative class');
        if ($class->isUnqualified() && isset($this->namedDoubles[$first])) {
            return '\\'.($this->doubleNamespace!=='' ? $this->doubleNamespace.'\\' : '').$class;
        }
        if (!$class->isFullyQualified() && $this->namespaced && !isset($this->imports[$first])) {
            // A class of the namespace of the test, unless the code comes from another file.
            must($this->testingApi && $this->imports===$this->fileImports,$class,'unresolved class');
            array_unshift($parts,...explode('\\',$this->doubleNamespace));
        } elseif (!$class->isFullyQualified()) $parts[0] = $this->imports[$first] ?? $parts[0];
        $name = implode('\\',$parts);
        if (isset($this->loadedClasses[strtolower($name)])) {
            $this->calledNames['\\'.$name] = true;
            return '\\'.$name;
        }
        if (!isset($this->fixtureClasses[$name]) && !isset($this->namedDoubles[strtolower($name)])) $name = $this->facadeAlias($name);
        if (!$type && in_array($name,['Artisan','Schema','Bus','DB','Http','Queue','Cache','Mail','Storage','Event','Log','Notification'],true)) {
            return '\\Illuminate\\Support\\Facades\\'.$name;
        }
        if (!$type && $name==='Str') return '\\Illuminate\\Support\\Str';
        if (isset($this->fixtureClasses[$name]) || isset($this->namedDoubles[strtolower($name)])) return '\\'.$name;
        if ($type) return '\\'.$name;
        $listed = in_array($name,[
            'Stancl\\Tenancy\\Resolvers\\DomainTenantResolver','Stancl\\Tenancy\\Bootstrappers\\TenantConfigBootstrapper','setasign\\Fpdi\\PdfParser\\StreamReader','FPDF','OpenSpout\\Common\\Entity\\Cell\\FormulaCell',
            'Symfony\\Component\\Mailer\\Exception\\TransportException',
            'Symfony\\Component\\ExpressionLanguage\\ExpressionFunction','Aws\\DynamoDb\\Marshaler',
            'LaravelJsonApi\\Testing\\MakesJsonApiRequests','Stancl\\Tenancy\\Events\\TenancyInitialized',
            'Webklex\\PHPIMAP\\Exceptions\\AuthFailedException','Sentry\\EventId','Webklex\\PHPIMAP\\Config',
            'Laravel\\SerializableClosure\\Exceptions\\InvalidSignatureException',
            'Symfony\\Component\\Process\\Exception\\ProcessTimedOutException','Symfony\\Component\\Process\\Exception\\ProcessFailedException','Webklex\\PHPIMAP\\Exceptions\\ImapServerErrorException',
            'Arcanist\\Exception\\CannotUpdateStepException','Faker\\Factory',
            'OpenSpout\Common\Entity\Style\CellVerticalAlignment','Webklex\PHPIMAP\ClientManager',
            'League\Flysystem\Local\LocalFilesystemAdapter','League\Flysystem\UnableToCheckFileExistence',
            'LaravelJsonApi\Core\Json\Hash','Closure','League\Flysystem\UnableToWriteFile','OpenSpout\Common\Entity\Style\Border',
            'OpenSpout\Common\Entity\Style\BorderPart','DateTimeZone','OpenSpout\Common\Entity\Style\CellAlignment','League\Flysystem\Filesystem','ArgumentCountError','setasign\\Fpdi\\PdfParser\\CrossReference\\CrossReferenceException',
            'Laravel\\Telescope\\Watchers\\QueryWatcher','Laravel\\Fortify\\Fortify',
            'OpenSpout\\Common\\Entity\\Cell\\StringCell','League\\Flysystem\\UnableToGenerateTemporaryUrl',
            'setasign\\Fpdi\\Fpdi','Webklex\\PHPIMAP\\Exceptions\\ConnectionFailedException',
            'Arcanist\\Exception\\UnknownStepException','Symfony\\Component\\ExpressionLanguage\\SyntaxError',
            'JsonSerializable','NumberToWords\\Exception\\InvalidArgumentException',
            'OpenSpout\\Common\\Exception\\IOException',
            'PHPUnit\\Framework\\Constraint\\IsEqual','PHPUnit\\Framework\\Constraint\\IsIdentical',
            'Aws\\SecretsManager\\SecretsManagerClient','Aws\\SecretsManager\\Exception\\SecretsManagerException',
            'Symfony\\Component\\Mime\\Crypto\\DkimSigner','Laravel\\Passport\\Token','Laravel\\Telescope\\EntryType',
            'Sentry\\ClientBuilder','Sentry\\State\\Hub','Sentry\\SentrySdk','Sentry\\Transport\\ResultStatus',
            'Sentry\\Transport\\Result','Illuminate\\Database\\Schema\\Builder',
            'ReflectionClassConstant','ReflectionObject','Cron\\CronExpression','Dotenv\\Dotenv',
            'Sentry\\Breadcrumb','Sentry\\ClientBuilder','Sentry\\Transport\\Result','Sentry\\Transport\\ResultStatus',
            'Sentry\\Laravel\\Http\\SetRequestMiddleware','Sentry\\Tracing\\Span','Sentry\\Tracing\\SpanContext',
            'Laravel\\Telescope\\Telescope','Sentry\\Event','Sentry\\Transport\\TransportInterface','League\\Flysystem\\UnableToReadFile',
            'Laravel\\Vapor\\VaporJobTimedOutException','DirectoryTree\\ImapEngine\\Message',
            'ReflectionEnum','ReflectionEnumUnitCase','ReflectionEnumBackedCase','Laravel\\Octane\\CurrentApplication',
            'Spatie\\MediaLibrary\\MediaCollections\\Models\\Collections\\MediaCollection',
            'PHPUnit\\Framework\\AssertionFailedError','PhpToken','Ramsey\\Uuid\\Uuid','OpenSpout\\Reader\\CSV\\Reader',
            'DirectoryTree\\ImapEngine\\Testing\\FakeFolder','DirectoryTree\\ImapEngine\\Testing\\FakeMailbox',
            'DirectoryTree\\ImapEngine\\Message','LaravelJsonApi\\Core\\Document\\ErrorList','LaravelJsonApi\\Core\\Document\\Error','UnhandledMatchError',
            'Normalizer','League\\Flysystem\\Config','Laravel\\Passport\\Bridge\\RefreshTokenRepository',
            'DirectoryTree\\ImapEngine\\MessageParser','ZBateson\\MailMimeParser\\MailMimeParser',
            'Intervention\\Image\\ImageManager','Intervention\\Image\\Drivers\\Imagick\\Driver',
            'Intervention\\Image\\Drivers\\Gd\\Driver','Aws\\Exception\\AwsException','Symfony\\Component\\Yaml\\Yaml',
            'TCPDF','SimpleXMLElement','Imagick','ImagickDraw','ImagickPixel','ImagickException','DOMDocument','DOMXPath','DOMElement','Error','TypeError','ValueError','ArithmeticError','DivisionByZeroError','ArgumentCountError',
            'ExpoSDK\\Expo','GuzzleHttp\\Middleware','GuzzleHttp\\HandlerStack','GuzzleHttp\\Handler\\MockHandler','GuzzleHttp\\Client','GuzzleHttp\\Promise\\Create',
            'GuzzleHttp\\Psr7\\Request','GuzzleHttp\\Psr7\\Utils','GuzzleHttp\\Exception\\RequestException',
            'OpenSpout\\Common\\Entity\\Row','OpenSpout\\Common\\Entity\\Cell','Webklex\\PHPIMAP\\IMAP',
            'Aws\\DynamoDb\\DynamoDbClient','Aws\\Command','Opis\\JsonSchema\\Helper','Opis\\JsonSchema\\Validator',
            'Symfony\\Component\\Mailer\\Transport\\Smtp\\Stream\\SocketStream',
            'ZipArchive','DirectoryIterator','RecursiveDirectoryIterator','RecursiveIteratorIterator','FilesystemIterator','SplFileInfo',
            'Webklex\\PHPIMAP\\Support\\MessageCollection','Webklex\\PHPIMAP\\Folder',
            'Workflow\\Models\\StoredWorkflow','Workflow\\WorkflowStub','Aws\\MockHandler',
            'Aws\\DynamoDb\\Exception\\DynamoDbException','LaravelJsonApi\\Core\\Facades\\JsonApi','LaravelJsonApi\\Validation\\Rules\\AllowedIncludePaths',
            'Laravel\\Mcp\\Response','Laravel\\Mcp\\Server\\Testing\\TestResponse','Laravel\\Telescope\\Telescope',
            'Rap2hpoutre\\FastExcel\\FastExcel','Barryvdh\\DomPDF\\Facade\\Pdf','OpenSpout\\Writer\\XLSX\\Writer',
            'OpenSpout\\Reader\\XLSX\\Reader','Symfony\\Component\\Mime\\Address',
            'Exception','InvalidArgumentException','DomainException','LogicException','RuntimeException','UnexpectedValueException','OutOfBoundsException','DateTimeImmutable','DateTime','DateTimeZone','ReflectionClass','ReflectionMethod','ReflectionProperty','ReflectionFunction','ReflectionException','Symfony\\Component\\Console\\Command\\Command',
            'Webklex\\PHPIMAP\\Message','Webklex\\PHPIMAP\\Header','Webklex\\PHPIMAP\\Attachment',
            'LaravelJsonApi\\Core\\Schema\\Container','LaravelJsonApi\\Core\\Schema\\Schema',
            'LaravelJsonApi\\Core\\Support\\ContainerResolver','LaravelJsonApi\\Core\\Server\\ServerRepository',
            'LaravelJsonApi\\Contracts\\Schema\\Schema','LaravelJsonApi\\Contracts\\Schema\\Container',
            'LaravelJsonApi\\Contracts\\Server\\Server','LaravelJsonApi\\Core\\Exceptions\\JsonApiException','LaravelJsonApi\\Testing\\TestResponse',
            'Spatie\\MediaLibrary\\MediaCollections\\Models\\Media','Laravel\\Mcp\\Request','Arcanist\\StepResult',
            'Dom\\HTMLDocument','Psr\\Http\\Message\\StreamInterface','BackedEnum','UnitEnum','ReflectionParameter','PDOException','SoapFault',
            'Webklex\\PHPIMAP\\Support\\AttachmentCollection','Webklex\\PHPIMAP\\Connection\\Protocols\\Response',
            'Symfony\\Component\\Mailer\\Transport\\Smtp\\SmtpTransport','Symfony\\Component\\Mime\\Email','Symfony\\Component\\Mailer\\SentMessage',
            'Minishlink\\WebPush\\VAPID','GuzzleHttp\\Psr7\\FnStream','Webklex\\PHPIMAP\\Support\\FolderCollection',
            'League\\Flysystem\\UnableToCheckExistence','League\\Flysystem\\UnableToListContents',
            'Laravel\\Octane\\Events\\RequestReceived','Laravel\\Octane\\ApplicationGateway','Laravel\\Octane\\ApplicationFactory','Laravel\\Octane\\Events\\TaskReceived','Laravel\\Octane\\Events\\TickReceived',
            'GuzzleHttp\\Exception\\ConnectException',
            'PragmaRX\\Google2FA\\Google2FA','NunoMaduro\\Essentials\\Configurables\\SetDefaultPassword',
            'GuzzleHttp\\Psr7\\PumpStream','GuzzleHttp\\Psr7\\Utils','GuzzleHttp\\Promise\\Create',
            'Aws\\S3\\Exception\\S3Exception','GuzzleHttp\\Psr7\\Response','GuzzleHttp\\Promise\\PromiseInterface','Aws\\Result',
            'LaravelJsonApi\\Contracts\\Server\\Repository',
            'Pest\\Plugins\\Tia\\WatchPatterns','DateTimeInterface','stdClass','ArrayObject','ArrayIterator','IteratorAggregate','Symfony\\Component\\Mime\\RawMessage','Symfony\\Component\\Mime\\Part\\DataPart','Lcobucci\\JWT\\Signer\\Key\\InMemory','Lcobucci\\JWT\\JwtFacade','Lcobucci\\JWT\\Signer\\Hmac\\Sha256','Lcobucci\\JWT\\Token\\Parser','Lcobucci\\JWT\\Encoding\\JoseEncoder',
            'Workflow\\WorkflowOptions','Symfony\\Component\\Mailer\\Envelope','Laravel\\Vapor\\VaporJobTimedOutException',
            'Symfony\\Component\\Mailer\\Exception\\UnexpectedResponseException','DateInterval','DatePeriod','Stringable','Countable','Throwable','ErrorException',
            'JsonException','LengthException','OverflowException','UnderflowException','RangeException','BadMethodCallException',
            'Mockery','Mockery\\MockInterface','Mockery\\LegacyMockInterface','Mockery\\Expectation',
            'Symfony\\Component\\ExpressionLanguage\\ExpressionLanguage'],true) ||
            str_starts_with($name,'PhpOffice\\PhpWord\\') || str_starts_with($name,'PhpOffice\\PhpSpreadsheet\\') ||
            str_starts_with($name,'Symfony\\Component\\Console\\') || str_starts_with($name,'Symfony\\Component\\Finder\\') ||
            str_starts_with($name,'Spatie\\LaravelData\\') || str_starts_with($name,'Spatie\\Activitylog\\') ||
            str_starts_with($name,'Laravel\\Ai\\') || str_starts_with($name,'Database\\Factories\\') || str_starts_with($name,'Database\\Seeders\\') ||
            str_starts_with($name,'Symfony\\Component\\HttpKernel\\Exception\\') || str_starts_with($name,'App\\') || str_starts_with($name,'Symfony\\Component\\HttpFoundation\\') || str_starts_with($name,'Carbon\\') || str_starts_with($name,'Tests\\') || str_starts_with($name,'Illuminate\\') || str_starts_with($name,'Laravel\\Sanctum\\') || str_starts_with($name,'Laravel\\Pennant\\') || str_starts_with($name,'Laravel\\Telescope\\') || str_starts_with($name,'LaravelJsonApi\\Core\\') || str_starts_with($name,'LaravelJsonApi\\Eloquent\\') || str_starts_with($name,'Spatie\\Permission\\') || in_array($name,['Spatie\\PdfToImage\\Pdf','Spatie\\PdfToImage\\Enums\\OutputFormat'],true);
        // unit/page.php has these for a page.
        $listed = $listed || in_array($name,projectNames('classes'),true) || ($this->browserPage && in_array($name,['Pest\\Browser\\Playwright\\Playwright','Pest\\Browser\\Enums\\BrowserType'],true));
        $reason = $listed ? null : $this->outsideApplication($name);
        must($reason===null,$class,(string)$reason);
        return '\\'.$name;
    }

    // StatusEnum::ACTIVE->value is the same in the Rust enum, which RustSource writes from PHP's.
    private function enumScalar(E $x): ?string
    {
        if (!$x instanceof E\PropertyFetch || !$x->name instanceof Identifier || !in_array((string)$x->name,['value','name'],true) ||
            !$x->var instanceof E\ClassConstFetch || !$x->var->class instanceof Name || !$x->var->name instanceof Identifier ||
            $x->var->class->isSpecialClassName()) return null;
        $class = ltrim($this->name($x->var->class,true),'\\');
        $case = (string)$x->var->name;
        if (!array_key_exists($case,$this->enumCases($class))) return null;
        if ((string)$x->name==='value' && $this->enumSources[$class][1]->scalarType===null) return null;
        $this->sourceHashes[$class] = $this->enumSources[$class][0];
        return 'Value::from(app_enum!("'.str_replace('\\','::',$class).'", '.$case.', '.$x->name.'))';
    }

    // The cases of an enum whose values are all literals: name => value, or null without one.
    private function enumCases(string $class): array
    {
        if (isset($this->enumCaseValues[$class])) return $this->enumCaseValues[$class];
        $cases = [];
        foreach ($this->enumSources[$class][1]->stmts ?? [] as $case) {
            if (!$case instanceof T\EnumCase) continue;
            $value = $case->expr;
            if ($value instanceof E\UnaryMinus && $value->expr instanceof S\Int_) $value = new S\Int_(-$value->expr->value);
            if (($value && !$value instanceof S\String_ && !$value instanceof S\Int_) || in_array((string)$case->name,['self','Self','super','crate'],true))
                return $this->enumCaseValues[$class] = [];
            $cases[(string)$case->name] = $value?->value;
        }
        return $this->enumCaseValues[$class] = $cases;
    }

    // Whether Rust has this case of an enum. The file that uses it then depends on the enum's source.
    public function isEnumCase(string $class, string $case): bool
    {
        if (!array_key_exists($case,$this->enumCases($class))) return false;
        $this->sourceHashes[$class] = $this->enumSources[$class][0];
        return true;
    }

    // The Rust enum of a PHP enum. The comment lets the build notice a changed enum.
    public function rustEnum(string $class): string
    {
        $cases = $this->enumCases($class);
        $type = match (true) { is_int(reset($cases))=>': i64', is_string(reset($cases))=>": &'static str", default=>'' };
        $code = "// enum $class {$this->enumSources[$class][0]}\nphp_enum! {\n    pub enum ".$this->enumName($class).$type.' = '.str_replace('\\','::',$class)." {\n";
        foreach ($cases as $name=>$value) $code .= "        $name".match (true) {
            is_int($value)=>" = $value", is_string($value)=>' = '.quoteRs($value), default=>'' }.",\n";
        return $code."    }\n}\n";
    }

    // The short name, with the parent namespace when two enums share it.
    public function enumName(string $class): string
    {
        if ($this->enumNames===null) {
            $short = [];
            foreach (array_keys($this->enumSources) as $name) $short[substr(strrchr('\\'.$name,'\\'),1)][] = $name;
            $this->enumNames = [];
            foreach ($short as $base=>$names) foreach ($names as $name) {
                $this->enumNames[$name] = count($names)===1 ? (string)$base : str_replace('\\','',substr($name,(int)strpos($name,'\\')+1));
            }
        }
        return $this->enumNames[$class];
    }

    private function invoke(string $symbol, array $args, ?string $index=null): string
    {
        if ($symbol==='\Ramsey\Uuid\Uuid::uuid7()') $symbol='TemporaryFiles::freshUuid()';
        // Explicit container resolution, facade state and the test harness
        // require the regular application lifecycle, even in a Unit batch.
        if ($this->needsFreshApplication($symbol)) $this->freshApplication = true;
        $operation = match ($symbol) {
            '(static fn(string $v) => $v)($args[0])' => 'string',
            '(static fn(int $v) => $v)($args[0])' => 'int',
            '(static fn(array $v) => $v)($args[0])' => 'typed_array',
            '(static fn(bool $v) => $v)($args[0])' => 'bool',
            '\\strrchr($args[0], $args[1])' => 'strrchr',
            '($args[0][$args[1]] ?? null)',
            '($args[0][$args[1]][$args[2]] ?? null)',
            '($args[0][$args[1]][$args[2]][$args[3]] ?? null)' => 'lookup',
            'isset($args[0][$args[2]][$args[1]])' => 'isset_nested',
            '(static function(array $a,$i,$j){$a[$i][$j] ??= [];return $a;})(...$args)' => 'ensure_array',
            '(static function($a,$k,$v){$a[$k]=$v;return $a;})(...$args)',
            '(static function(array|\ArrayAccess|null $items,array $args) { $items[$args[1]] = $args[2]; return $items; })($args[0],$args)',
            '(static function(array|\ArrayAccess|null $items,array $args) { $items[$args[1]][$args[2]] = $args[3]; return $items; })($args[0],$args)',
            '(static function(array|\ArrayAccess|null $items,array $args) { $items[$args[1]][$args[2]][$args[3]] = $args[4]; return $items; })($args[0],$args)' => 'put_nested',
            '(static function(array|\\ArrayAccess|null $items,array $args) { $items[] = $args[1]; return $items; })($args[0],$args)' => 'append',
            '(static function(array|\\ArrayAccess|null $items,array $args) { $items[$args[1]][] = $args[2]; return $items; })($args[0],$args)' => 'append_nested',
            '\\is_array($args[0])' => 'array',
            '\\in_array($args[0], $args[1], $args[2])', '\\in_array($args[0], $args[1])' => 'contains',
            '\\ltrim($args[0])', '\\ltrim($args[0], $args[1])' => 'ltrim',
            '\\rtrim($args[0])', '\\rtrim($args[0], $args[1])' => 'rtrim',
            '\\trim($args[0])', '\\trim($args[0], $args[1])' => 'trim',
            '\\implode($args[0], $args[1])' => 'implode',
            '\\str_replace($args[0], $args[1], $args[2])' => 'str_replace',
            '\\array_key_exists($args[0], $args[1])' => 'key_exists',
            '\\array_unique($args[0])' => 'unique',
            '(static function($a,...$values) { $result = \\array_pop($a,...$values); return [$result,$a]; })(...$args)' => 'pop_pair',
            '(static function($a,...$values) { $result = \\array_shift($a,...$values); return [$result,$a]; })(...$args)' => 'shift_pair',
            '(static function($a,...$values) { $result = \\array_push($a,...$values); return [$result,$a]; })(...$args)' => 'push_pair',
            '($args[0] . $args[1])', 'implode("",$args)' => 'concat',
            '(is_object($args[0]) ? $args[0] : array_key_first([$args[0] => true]))' => 'key',
            '(++$args[0])' => 'inc',
            '(--$args[0])' => 'dec',
            '($args[0] - $args[1])' => 'sub',
            '($args[0] + $args[1])' => 'add',
            '($args[0] & $args[1])' => 'bit_and',
            '($args[0] > $args[1])' => 'gt',
            '($args[0] <= $args[1])' => 'le',
            '(string)$args[0]' => 'cast_string',
            '\\strlen($args[0])' => 'strlen',
            '\\str_starts_with($args[0], $args[1])' => 'starts',
            '\\str_ends_with($args[0], $args[1])' => 'ends',
            '\\is_string($args[0])' => 'is_string',
            '\\strpos($args[0], $args[1])' => 'strpos',
            '\\substr($args[0], $args[1])' => 'substr',
            '\\substr($args[0], $args[1], $args[2])' => 'substr',
            '\\strpos($args[0], $args[1], $args[2])' => 'strpos',
            '\\explode($args[0], $args[1])' => 'explode',
            '\\array_values($args[0])' => 'values',
            '\\count($args[0])' => 'count',
            '($args[0] < $args[1])' => 'lt',
            '(static fn($a,int|float|string|\\DateTimeInterface $b) => $a > $b)($args[0],$args[1])' => 'gt',
            '(static fn($a,int|float|string|\\DateTimeInterface $b) => $a < $b)($args[0],$args[1])' => 'lt',
            '(static fn($a,int|float|string|\\DateTimeInterface $b) => atLeast($a,$b))($args[0],$args[1])' => 'ge',
            '(static fn($a,int|float|string|\\DateTimeInterface $b) => atLeast($b,$a))($args[0],$args[1])' => 'le',
            '($args[0] >= $args[1])' => 'ge',
            default => preg_match('/^\\\\T_[A-Z_]+$/D',$symbol) && !$args ? 'token' : null,
        };
        if ($this->testingApi && ($written=$this->arrayWrite($symbol,$args))!==null) {
            $temp = '_result_'.$this->calls++;
            $this->lines[] = "let $temp = $written?;";
            return $temp;
        }
        // A literal already has the declared type of the parameter that receives it.
        if (in_array($operation,['string','int','bool','typed_array'],true) && count($args)===1 && self::literalOf($operation,$args[0])) return $args[0];
        // [...$a, $b, ...$c]: the op names which operands are spread.
        if ($operation===null && str_contains($symbol,'...') && preg_match_all('/(\.\.\.)?\$args\[(\d+)\]/',$symbol,$items,PREG_SET_ORDER) &&
            $symbol==='['.implode(',',array_map(static fn($m)=>$m[0],$items)).']' &&
            array_map(static fn($m)=>(int)$m[2],$items)===array_keys($args))
            $operation='spread:'.implode('',array_map(static fn($m)=>$m[1]==='' ? 'v' : 's',$items));
        // PHP sends the contents of a PhpToken once. Any other object goes back to PHP.
        if ($this->readsTokens) $operation ??= match ($symbol) {
            '$args[0]->id' => 'token_id',
            '$args[0]->text' => 'token_text',
            '$args[0]->line' => 'token_line',
            '$args[0]->pos' => 'token_pos',
            '$args[0]->is($args[1])' => 'token_is',
            '$args[0]->isIgnorable()' => 'token_ignorable',
            default => null,
        };
        $invoke = $operation === null ? 'app.call(' : 'app.scalar("'.$operation.'", ';
        if ($operation===null && $index===null) [$symbol,$args] = $this->fuse($symbol,$args);
        $symbol = (int)$this->strict.$symbol;
        $fresh = !isset($this->bindings[$symbol]);
        $id = $this->bindings[$symbol] ??= count($this->bindings);
        $temp = '_result_'.$this->calls++;
        $this->rememberResult($temp,substr($symbol,1));
        if ($operation==='isset_nested' && preg_match('/^(_state_[0-9]+_[0-9]+)\.clone\(\)$/D',$args[0],$match)) {
            // Borrow loop state for read-only lookups. Keep the PHP fallback
            // for coercible offsets and objects, evaluating each key once.
            $this->lines[] = "let $temp = { let inner = ".$args[1]."; let outer = ".$args[2].';';
            if ($index!==null) {
                $this->lines[] = "if let (Some(keys), Text(bytes)) = (&$index, &inner) { Bool(keys.contains(bytes)) } else {";
            }
            $this->lines[] = "match ".$match[1].".nested_isset(&outer, &inner) { Some(found) => Bool(found),";
            $this->lines[] = "None => app.call($id, vec![".$args[0].", inner, outer])?, } ".($index!==null ? "} " : "")."};";
            return $temp;
        }
        $peek = match (true) {
            in_array($operation,['lookup','count'],true) => $operation,
            $symbol===(int)$this->strict.'isset($args[0][$args[1]])' => 'isset',
            default => null,
        };
        if ($peek && $this->testingApi) {
            $base = preg_replace('/^(_[a-z]+(?:_[0-9]+)+)\.clone\(\)$/D','$1',$args[0]);
            $keys = 'list!['.implode(', ',array_map(static fn($key)=>"arg!($key)",array_slice($args,1))).']';
            $read = match ($peek) { 'lookup'=>"lookup($keys)?", 'isset'=>"has($keys)?", default=>'len()?' };
            $this->lines[] = "let $temp = ".($peek==='isset' ? "Bool($base.$read);" : "$base.$read;");
            return $temp;
        }
        if ($peek && preg_match('/^(_[a-z]+(?:_[0-9]+)+)\.clone\(\)$/D',$args[0],$match)) {
            // Borrow the local instead of copying the whole array for one read.
            $this->lines[] = "let $temp = { let keys = [".implode(', ',array_slice($args,1))."]; match ".$match[1].".peek(\"$peek\", &keys) { Some(found) => found,";
            $this->lines[] = 'None => { let mut args = vec!['.$args[0].']; args.extend(keys); '.$invoke.$id.', args)? } } };';
            return $temp;
        }
        $this->lines[] = $line = 'let '.$temp.' = '.$invoke.$id.', vec!['.implode(', ',$args).'])?;';
        if ($operation===null) $this->issued = [$temp=>[$symbol,$args,$line,$fresh]]+array_slice($this->issued,0,12,true);
        return $temp;
    }

    // An assignment to an entry of an array that Rust holds, or null for any other step.
    private function arrayWrite(string $symbol, array $args): ?string
    {
        if (!$args) return null;
        $base = preg_replace('/^(_?[a-z]\w*)\.clone\(\)$/D','$1',$args[0]);
        if ($symbol==='(++$args[0])') return "$base.after(1)";
        if ($symbol==='(--$args[0])') return "$base.after(-1)";
        if (count($args)<2) return null;
        $value = 'arg!('.end($args).')';
        $keys = static fn($keys)=>'list!['.implode(', ',array_map(static fn($key)=>"arg!($key)",$keys)).']';
        if ($symbol==='(static function($a,$k,$v){$a[$k]=$v;return $a;})(...$args)') return "$base.with_entry(".$keys([$args[1]]).", $value)";
        if (!preg_match('/^\(static function\(array\|\\\\ArrayAccess\|null \$items,array \$args\) \{ (.*) return \$items; \}\)\(\$args\[0\],\$args\)$/D',$symbol,$m)) return null;
        $path = static fn($from,$to)=>implode('',array_map(static fn($i)=>"[\$args[$i]]",$from<=$to ? range($from,$to) : []));
        $last = count($args)-1;
        return match ($m[1]) {
            '$items'.$path(1,$last-1).' = $args['.$last.'];'=>$last>1 ? "$base.with_entry(".$keys(array_slice($args,1,-1)).", $value)" : null,
            '$items[] = $args[1];'=>"$base.with_item($value)",
            '$items[$args[1]][] = $args[2];'=>"$base.with_item_at(arg!($args[1]), $value)",
            '$items'.$path(1,$last-1).'[] = $args['.$last.'];'=>"$base.with_item_in(".$keys(array_slice($args,1,-1)).", $value)",
            'unset($items'.$path(1,$last).');'=>"$base.without_entry(".$keys(array_slice($args,1)).')',
            default=>null,
        };
    }

    // Whether $code is one Rust literal of this parameter type.
    private static function literalOf(string $type, string $code): bool
    {
        if ($type==='string') return preg_match('/^(?:text|class_name)\("(?:[^"\\\\]|\\\\.)*"\)$/D',$code)===1;
        if ($type==='int') return preg_match('/^Int\(-?\d+\)$/D',$code)===1;
        if ($type==='bool') return preg_match('/^Bool\((?:true|false)\)$/D',$code)===1;
        if (!str_starts_with($code,'Array(vec![')) return false;
        // The parenthesis that opens the array closes at the end.
        for ($i=0,$depth=0,$n=strlen($code);$i<$n;++$i) {
            $c = $code[$i];
            if ($c==='"') {
                for (++$i;$i<$n && $code[$i]!=='"';++$i) if ($code[$i]==='\\') ++$i;
            } elseif ($c==='(' || $c==='[') ++$depth;
            elseif (($c===')' || $c===']') && --$depth===0) return $i===$n-1;
        }
        return false;
    }

    private function call(string $target, $x, array $values = []): string
    {
        // A service may mutate or retain a reference to a caller's local.
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier &&
            $target==='$args[0]->'.$x->name && count($values)===1) {
            $owner=null;
            if (called($x->var,['app']) && count($x->var->args)===1 &&
                ($class=$x->var->args[0]->value) instanceof E\ClassConstFetch &&
                $class->class instanceof Name && (string)$class->name==='class') {
                $owner=ltrim($this->name($class->class,true),'\\');
            } elseif ($x->var instanceof E\New_ && $x->var->class instanceof Name) {
                $owner=ltrim($this->name($x->var->class,true),'\\');
            } elseif (($receiverKey=$this->callbackKey($x->var))!==null) {
                $owner=$this->fixtureReceivers[$receiverKey] ?? null;
            }
            $owner ??= $this->factoryOwner($x->var);
            $signature=$owner===null ? null : $this->serviceOutputs[$owner][strtolower((string)$x->name)] ??
                $this->applicationOutputs($owner,(string)$x->name);
            if ($signature && ($outputs=$this->outputPositions($x,[$signature]))) {
                $this->sourceHashes[$owner]=$signature['hash'];
                return $this->outputArguments($x,$outputs,$values,$target);
            }
            // Of an object of unknown class, only the name of the method is known.
            if ($owner===null && ($outputs=$this->outputPositions($x))) return $this->outputArguments($x,$outputs,$values,$target,false);
        }
        if ($x instanceof E\StaticCall && $x->args && ($outputs=$this->staticOutputs($x))) return $this->outputArguments($x,$outputs,$values,$target);
        if ($x instanceof E\New_ && $x->class instanceof Name && $x->args && isset($this->referenceMethods()['__construct'])) {
            $owner=ltrim($this->name($x->class,true),'\\');
            $signature=$this->serviceOutputs[$owner]['__construct'] ?? $this->applicationOutputs($owner,'__construct');
            if ($signature) {
                $this->sourceHashes[$owner]=$signature['hash'];
                if ($outputs=$this->outputPositions($x,[$signature]))
                    return $this->outputArguments($x,$outputs,$values,$target);
            }
        }
        $parts = $this->arguments($x,$values);
        $code=$this->checksArguments($target,$x).'('.$parts.')';
        if ($target==='\\PHPUnit\\Framework\\Assert::assertEquals' || $target==='\\PHPUnit\\Framework\\Assert::assertNotEquals')
            $code='guardedComparison(static fn()=>'.$code.')';
        return $this->invoke($code,$values);
    }

    private function arguments($x, array &$values): string
    {
        $parts = [];
        foreach ($x->args as $arg) {
            must($arg instanceof PhpParser\Node\Arg && !$arg->byRef,$arg,'unsupported parameter');
            $parts[] = ($arg->name ? $arg->name.': ' : ($arg->unpack ? '...' : '')).'$args['.count($values).']';
            $expr = $arg->value;
            if ($expr instanceof E\Assign && $expr->var instanceof E\Variable && is_string($expr->var->name)) {
                // Capture the value at this argument position, before evaluating later arguments.
                $this->statement(new T\Expression($expr));
                $values[] = $this->localValue($expr->var->name);
            } else {
                $values[] = $this->value($expr);
            }
        }
        return implode(', ',$parts);
    }

    // The arguments that a static method of the application writes.
    private function staticOutputs(E\StaticCall $x): array
    {
        if (!$x->class instanceof Name || !$x->name instanceof Identifier || !isset($this->referenceMethods()[strtolower((string)$x->name)])) return [];
        $owner=ltrim($this->name($x->class,true),'\\');
        $signature=$this->serviceOutputs[$owner][strtolower((string)$x->name)] ?? $this->applicationOutputs($owner,(string)$x->name);
        $outputs=$signature ? $this->outputPositions($x,[$signature]) : [];
        if ($outputs) $this->sourceHashes[$owner]=$signature['hash'];
        return $outputs;
    }

    // PendingDispatch submits in its destructor. Run the whole statement in one
    // PHP call so the bridge never retains it past the statement.
    private function discardedDispatch($x): bool
    {
        $links=[];
        $names=[];
        for ($base=$x; $base instanceof E\MethodCall; $base=$base->var) {
            if (!$base->name instanceof Identifier || $base->isFirstClassCallable()) return false;
            $links[]=$base;
            $names[]=(string)$base->name;
        }
        $static=$base instanceof E\StaticCall && $base->class instanceof Name && $base->name instanceof Identifier;
        // The dispatch() of a component under test sends it an event.
        if ($this->isComponent($x)) return false;
        $dispatches=['dispatch','dispatchIf','dispatchUnless'];
        $receiver=null;
        if (!$static && !called($base,['dispatch'])) {
            // An application object can also return PendingDispatch. Evaluate its
            // receiver once, then discard the method's result in PHP.
            if (!$x instanceof E\MethodCall || !in_array((string)$x->name,$dispatches,true)) return false;
            $base=$x;
            $receiver=$x->var;
            $links=$names=[];
        }
        if ($base->isFirstClassCallable()) return false;
        $names[]=(string)$base->name;
        if (!array_intersect($names,$dispatches)) return false;
        foreach ($names as $name) must(!preg_match('/^(assert|expect|test|mock|should)/i',$name),$x,'test helper');
        // A call that writes in its arguments gives them back through call().
        if ($static && $this->staticOutputs($base)) return false;
        foreach ($receiver===null ? $links : [$base] as $link) if ($this->outputPositions($link)) return false;
        $values=$receiver===null ? [] : [$this->value($receiver)];
        $target=match (true) {
            $receiver!==null => '$args[0]->'.$base->name,
            $static => $this->name($base->class).'::'.$base->name,
            default => '\\dispatch',
        };
        $expression=$target.'('.$this->arguments($base,$values).')';
        foreach (array_reverse($links) as $link) {
            $expression.='->'.$link->name.'('.$this->arguments($link,$values).')';
        }
        $this->invoke('(static function() use ($args) { '.$expression.'; })()',$values);
        return true;
    }

    // Each of these checks returns the test, so the next one can follow it.
    private function databaseChain($expr): bool
    {
        $links = [];
        for ($base=$expr; $base instanceof E\MethodCall; $base=$base->var) {
            if (!$base->name instanceof Identifier || $base->isFirstClassCallable() ||
                !in_array((string)$base->name,['assertDatabaseHas','assertDatabaseMissing','assertDatabaseCount','assertDatabaseEmpty',
                    'assertSoftDeleted','assertNotSoftDeleted','assertModelExists','assertModelMissing'],true)) return false;
            $links[] = $base;
            if (called($base->var,['test'])) { $base = $base->var; break; }
        }
        if (count($links)<2 || !(($base instanceof E\Variable && $base->name==='this') || (called($base,['test']) && !$base->args))) return false;
        foreach (array_reverse($links) as $link) {
            $link = clone $link;
            $link->var = $base;
            must($this->databaseCheck($link),$link,'database check');
        }
        return true;
    }

    private function databaseCheck($expr): bool
    {
        if ($this->databaseChain($expr)) return true;
        if (!$expr instanceof E\MethodCall || !$expr->name instanceof Identifier ||
            !(($expr->var instanceof E\Variable && $expr->var->name==='this') ||
                (called($expr->var,['test']) && !$expr->var->args))) return false;
        $method = (string)$expr->name;
        if (in_array($method,['assertGuest','assertAuthenticated'],true)) {
            must(count($expr->args)<=1,$expr,'authentication guard');
            $guard = $expr->args ? $this->value(argsOf($expr,1)[0]) : 'Null';
            $this->context = true;
            $actual = $this->invoke('\auth()->guard($args[0])->check()',[$guard]);
            $expected = $method==='assertGuest' ? 'false' : 'true';
            $this->lines[] = 'assert_eq!('.$actual.', Bool('.$expected.'));';
            $this->recordCheck();
            return true;
        }
        if ($method==='assertAuthenticatedAs') {
            $args = argsOf($expr,count($expr->args)===2 ? 2 : 1);
            $user = $this->value($args[0]);
            $guard = isset($args[1]) ? $this->value($args[1]) : 'Null';
            $this->context = true;
            $actual = $this->invoke('\\auth()->guard($args[0])->user()',[$guard]);
            $this->lines[] = 'assert_ne!('.$actual.', Null);';
            $type = $this->invoke('($args[0] instanceof $args[1])',[$user.'.clone()',$actual.'.clone()']);
            $this->lines[] = 'assert_eq!('.$type.', Bool(true));';
            $id = $this->invoke('$args[0]->getAuthIdentifier()',[$actual]);
            $expected = $this->invoke('$args[0]->getAuthIdentifier()',[$user]);
            $this->lines[] = 'assert_eq!('.$id.', '.$expected.');';
            $this->recordCheck(3);
            return true;
        }
        $arity = match ($method) {
            'assertDatabaseHas','assertDatabaseMissing'=>[1,2,3],
            'assertSoftDeleted','assertNotSoftDeleted'=>[1,2,3,4],
            'assertDatabaseCount'=>[2,3],
            'assertDatabaseEmpty','expectsDatabaseQueryCount'=>[1,2],
            'assertModelExists','assertModelMissing'=>[1],
            default=>null,
        };
        if (!$arity) return false;
        must(in_array(count($expr->args),$arity,true),$expr,'database check arguments');
        $args = argsOf($expr,count($expr->args));
        must(!$args[0] instanceof E\Array_,$expr,'multiple database tables');
        $this->context = true;
        if ($method==='expectsDatabaseQueryCount') {
            $count = $this->value($args[0]);
            $conn = isset($args[1]) ? $this->value($args[1]) : 'Null';
            $this->invoke('watchQueries($args[0],$args[1])',[$count,$conn]);
            $this->recordCheck();
            return true;
        }
        if ($this->testingApi && $this->nativeDatabase($method,$args)) return true;
        $table = $this->value($args[0]);
        if ($method==='assertDatabaseCount' || $method==='assertDatabaseEmpty') {
            $empty = $method==='assertDatabaseEmpty';
            $want = $empty ? 'Int(0)' : $this->value($args[1]);
            $conn = $args[$empty?1:2] ?? null;
            $actual = $this->invoke('databaseQuery($args[0],$args[1])->count()',[$table,$conn ? $this->value($conn) : 'Null']);
        } else {
            if (($args[1] ?? null) instanceof E\Array_) {
                foreach ($args[1]->items as $item) must($item && ($item->key || $item->unpack),$expr,'multiple database rows');
            }
            $data = isset($args[1]) ? $this->value($args[1]) : 'Array(vec![])';
            $conn = isset($args[2]) ? $this->value($args[2]) : 'Null';
            if ($method==='assertSoftDeleted' || $method==='assertNotSoftDeleted') {
                $column = isset($args[3]) ? $this->value($args[3]) : 'text("deleted_at")';
                $deleted = $method==='assertSoftDeleted' ? 'true' : 'false';
                $actual = $this->invoke('databaseSoftState($args[0],$args[1],$args[2],$args[3],'.$deleted.')',
                    [$table,$data,$conn,$column]);
                $want = 'Bool(true)';
            } else {
                $actual = $this->invoke('databaseHas($args[0],$args[1],$args[2])',[$table,$data,$conn]);
                $want = str_ends_with($method,'Missing') ? 'Bool(false)' : 'Bool(true)';
            }
        }
        $this->lines[] = 'assert_eq!('.$actual.', '.$want.', "'.$method.' at PHP line '.$expr->getStartLine().'");';
        $this->recordCheck();
        return true;
    }

    private function documentCheck(E\MethodCall $check, string $response): bool
    {
        $method = (string)$check->name;
        $status = match ($method) {
            'assertFetchedOne','assertFetchedOneExact','assertFetchedMany','assertFetchedManyExact',
            'assertFetchedManyInOrder','assertFetchedNone','assertFetchedNull','assertFetchedToOne',
            'assertFetchedToMany','assertFetchedToManyInOrder'=>200,
            'assertCreatedWithServerId','assertCreatedWithClientId'=>201,
            'assertError','assertExactError','assertHasError','assertHasExactError','assertErrors',
            'assertExactErrors','assertErrorStatus','assertExactErrorStatus','assertIsIncluded',
            'assertIncludes','assertIncluded','assertDoesntHaveIncluded','assertMeta','assertExactMeta',
            'assertDoesntHaveMeta','assertLinks','assertExactLinks','assertDoesntHaveLinks'=>0,
            default=>null,
        };
        if ($method==='assertJson') {
            $subset = $check->args[0]->value ?? null;
            if ($subset instanceof E\ArrowFunction && count($subset->params)===1 && !$subset->returnType) {
                $cursor = $subset->expr;
                $tested = false;
                while ($cursor instanceof E\MethodCall && $cursor->name instanceof Identifier &&
                    in_array((string)$cursor->name,['where','has','etc'],true)) {
                    $tested = $tested || (string)$cursor->name!=='etc';
                    $cursor = $cursor->var;
                }
                must($tested && $cursor instanceof E\Variable && $cursor->name===$subset->params[0]->var->name,
                    $check,'fluent JSON subset');
            } else must($subset instanceof E\Array_,$check,'literal JSON subset');
        }
        $laravel = ['assertJson','assertJsonPath','assertJsonFragment','assertJsonFragments','assertJsonMissing','assertJsonMissingExact',
            'assertJsonMissingPath','assertJsonStructure','assertExactJson','assertJsonValidationErrors',
            'assertJsonMissingValidationErrors','assertSessionHasErrorsIn','assertSessionHasNoErrors','assertJsonValidationErrorFor','assertHeader','assertHeaderMissing','assertSee','assertDontSee',
            'assertSeeText','assertDontSeeText','assertViewHas','assertContent','assertRedirect','assertRedirectToRoute'];
        if ($status===null && !in_array($method,$laravel,true)) return false;
        // Keep the framework's document validation, including JSON:API media
        // types, IDs and ordering. Never reduce these checks to HTTP status.
        $target = $status===null ? 'httpResponse' : 'apiResponse';
        if (in_array($method,['assertSee','assertDontSee'],true)) $target = 'textResponse';
        $result = $this->call($target.'($args[0])->'.$method,$check,[$response.'.clone()']);
        $this->lines[] = 'assert_eq!('.$result.', '.$response.', "'.$method.' at PHP line '.$check->getStartLine().'");';
        if ($status) {
            $actual = $this->invoke('responseStatus($args[0])',[$response.'.clone()']);
            $this->lines[] = 'assert_eq!('.$actual.', Int('.$status.'));';
        }
        $this->recordCheck();
        return true;
    }

    private int $explicitFailures = 0;
    // The checks that PHPUnit makes, in PHP. What the others fail with is no exception that PHP or the test can catch.
    private int $phpChecks = 0;

    private function recordCheck(int $count = 1): void
    {
        $this->checks += $count;
        $this->lines[] = "_checks.set(_checks.get() + $count);";
    }

    private function responseChecks($x): ?string
    {
        $checks = [];
        while ($x instanceof E\MethodCall && $x->name instanceof Identifier && !in_array((string)$x->name,projectNames('relation_methods'),true) && str_starts_with((string)$x->name,'assert')) {
            array_unshift($checks,$x);
            $x = $x->var;
        }
        if (!$checks) return null;
        $status = ['assertOk'=>200,'assertAccepted'=>202,'assertCreated'=>201,'assertForbidden'=>403,
            'assertMovedPermanently'=>301,'assertFound'=>302,'assertNotModified'=>304,'assertTemporaryRedirect'=>307,
            'assertPermanentRedirect'=>308,'assertPaymentRequired'=>402,'assertMethodNotAllowed'=>405,
            'assertNotAcceptable'=>406,'assertRequestTimeout'=>408,'assertGone'=>410,'assertUnsupportedMediaType'=>415,
            'assertFailedDependency'=>424,'assertServiceUnavailable'=>503,'assertBadRequest'=>400,'assertUnauthorized'=>401,'assertNotFound'=>404,'assertConflict'=>409,
            'assertUnprocessable'=>422,'assertTooManyRequests'=>429,'assertInternalServerError'=>500];
        $http = $this->testingApi && $this->isResponse($x);
        $component = $this->isComponent($x);
        $value = $this->value($x);
        $response = '_response_'.count($this->lines);
        $this->lines[] = "let $response = $value;";
        foreach ($checks as $check) {
            $this->markAssertion($check);
            $method = (string)$check->name;
            if ($component) {
                // Livewire's own check, or the macro of a package such as Filament. It throws when it fails.
                must(!$check->isFirstClassCallable(),$check,'component assertion callable');
                $this->call('componentUnderTest($args[0])->'.$method,$check,[$response.'.clone()']);
                $this->recordCheck();
                continue;
            }
            if ($this->testingApi && $this->nativeCheck($check,$response,$http)) continue;
            if (count($checks)===1 && (preg_match('/^assert[A-Z]\w*Within(?:Batch)?Limits?$/D',$method) ||
                (called($x,['app','resolve']) && count($x->args)===1 && ($service=$x->args[0]->value ?? null) instanceof E\ClassConstFetch &&
                    $service->class instanceof Name && str_starts_with($this->name($service->class,true),'\\App\\')))) {
                // An application precondition is not a test assertion.
                return $this->call('applicationGuard($args[0],'.var_export($method,true).')',$check,[$response]);
            }
            if (count($checks)===1 && preg_match('/^assert(?:CollectsTheSubmittedFile|Chosen|NotBeforePolicyStart|Issuable|ReceiptsHaveNoSettledCommissions|OpensThroughWizard|Authorized|Allowed|MinimumReceiptAmount|[A-Z]\w*Within(?:Batch)?Limits?|Usable|(?:Installments)?WithinPeriod|NoForeignSchema|Open(?:ForReceipts?|OnOwnPeriods)?|MayAuthor|Eligible|IssuableFromPublicEntry|Present|Readable|InstallmentsAddUp|InstallmentHistoryKept|SlotsAvailable|[A-Z]\w*(?:May|Can|Fits)[A-Z]\w*)$/D',$method)) {
                // An application precondition is not a test assertion.
                return $this->call('applicationGuard($args[0],'.var_export($method,true).')',$check,[$response]);
            }
            if (in_array($method,['assertDownload','assertRedirectContains','assertHasAttachedData','assertHasSubject','assertHasTo','assertHasCc','assertHasBcc',
                'assertHasFrom','assertHasReplyTo','assertSeeInHtml','assertSeeInText','assertHasAttachment'],true)) {
                $guard = in_array($method,['assertDownload','assertRedirectContains'],true) ? 'httpResponse' : 'mailable';
                $this->call($guard.'($args[0])->'.$method,$check,[$response.'.clone()']);
                $this->recordCheck();
                continue;
            }
            if (in_array($method,['assertRegistered','assertNotRegistered','assertOnlyJsonValidationErrors','assertCookieMissing'],true)) {
                $guard = in_array($method,['assertRegistered','assertNotRegistered'],true) ? 'mcpList' : 'httpResponse';
                $this->call($guard.'($args[0])->'.$method,$check,[$response.'.clone()']);
                $this->recordCheck();
                continue;
            }
            if ((count($checks)===1 || isset($this->fluentChecks[$method])) && $this->fakeAssertion($check,$response)) continue;
            if (in_array($method,['assertExists','assertMissing','assertDirectoryEmpty','assertEmpty','assertCount'],true)) {
                must(!$check->isFirstClassCallable(),$check,'filesystem assertion callable');
                $result = $this->call('filesystemAdapter($args[0])->'.$method,$check,[$response.'.clone()']);
                $this->lines[] = 'assert_eq!('.$result.', '.$response.');';
                $this->recordCheck();
                continue;
            }
            if (in_array($method,['assertNotFailed','assertFailed','assertFailedWith','assertDeleted',
                'assertNotDeleted','assertReleased','assertNotReleased'],true)) {
                must(!$check->isFirstClassCallable(),$check,'job assertion callable');
                $result = $this->call('queueJob($args[0])->'.$method,$check,[$response.'.clone()']);
                $this->lines[] = 'assert_eq!('.$result.', '.$response.');';
                $this->recordCheck();
                continue;
            }
            if (in_array($method,['assertHasErrors','assertHasNoErrors','assertStructuredContent',
                'assertNotificationCount','assertSentNotification','assertCompletionCount'],true)) {
                $result = $this->call('mcpResponse($args[0])->'.$method,$check,[$response.'.clone()']);
                $this->lines[] = 'assert_eq!('.$result.', '.$response.');';
                $this->recordCheck();
                continue;
            }
            if ($this->documentCheck($check,$response)) continue;
            if (in_array($method,self::RESPONSE_CHECKS,true)) {
                must(!$check->isFirstClassCallable(),$check,'response assertion callable');
                $this->call('httpResponse($args[0])->'.$method,$check,[$response.'.clone()']);
                $this->recordCheck();
                continue;
            }
            if ($method==='assertJsonCount') {
                must(in_array(count($check->args),[1,2],true),$check,'JSON count signature');
                $args = argsOf($check,count($check->args));
                $count = $this->value($args[0]);
                $path = isset($args[1]) ? $this->value($args[1]) : 'Null';
                $actual = $this->invoke('responseJson($args[0],$args[1])',[$response.'.clone()',$path]);
                $this->lines[] = 'assert!('.$actual.'.check("toHaveCount",&'.$count.')?, "assertJsonCount at PHP line '.$check->getStartLine().'");';
                $this->recordCheck();
                continue;
            }
            $range = match ($method) {
                'assertSuccessful'=>'200..=299',
                'assertClientError'=>'400..=499',
                'assertServerError'=>'500..=599',
                default=>null,
            };
            if ($method==='assertSuccessful') {
                // Also a PendingCommand method: decide on the receiver at runtime.
                argsOf($check,0);
                $actual = $this->invoke('successful($args[0])',[$response.'.clone()']);
                $this->lines[] = 'assert!(matches!('.$actual.', Bool(true)), "assertSuccessful at PHP line '.$check->getStartLine().': {:?}", '.$actual.');';
                $this->recordCheck();
                continue;
            }
            if ($range !== null) {
                argsOf($check,0);
                $actual = $this->invoke('responseStatus($args[0])',[$response.'.clone()']);
                $this->lines[] = 'assert!(matches!('.$actual.', Int('.$range.')), "'.
                    $method.' at PHP line '.$check->getStartLine().', got {:?}", '.$actual.');';
                $this->recordCheck();
                continue;
            }
            if ($method==='assertNoContent') {
                $statusCode = 'Int(204)';
                if ($check->args) {
                    [$code] = argsOf($check,1);
                    $statusCode = $this->value($code);
                } else argsOf($check,0);
                $actual = $this->invoke('responseStatus($args[0])',[$response.'.clone()']);
                $this->lines[] = 'assert_eq!('.$actual.', '.$statusCode.');';
                $content = $this->invoke('$args[0]->getContent()',[$response.'.clone()']);
                $this->lines[] = 'assert!('.$content.'.check("toBeEmpty",&Null)?);';
                $this->recordCheck(2);
                continue;
            }
            if (!isset($status[$method]) && !in_array($method,['assertStatus','assertStatusCode'],true)) {
                // An assertion of an object of the project, such as a fake or a page that PHP holds. It throws when it
                // fails, and only what it gives to PHPUnit counts.
                must(!$check->isFirstClassCallable(),$check,'assertion callable');
                $before = $this->invoke('\PHPUnit\Framework\Assert::getCount()',[]);
                $result = $this->call('$args[0]->'.$method,$check,[$response.'.clone()']);
                $response = '_response_'.count($this->lines);
                $this->lines[] = "let $response = $result;";
                $after = $this->invoke('\PHPUnit\Framework\Assert::getCount()',[]);
                $this->lines[] = 'if '.$after.'.check("toBeGreaterThan", &'.$before.')? {';
                $this->recordCheck();
                $this->lines[] = '}';
                continue;
            }
            if (in_array($method,['assertStatus','assertStatusCode'],true)) {
                $args = argsOf($check,count($check->args)===2 ? 2 : 1);
                $want = $this->value($args[0]);
                $message = $args[1] ?? null;
            } else {
                must(isset($status[$method]),$check,'unsupported '.$method);
                argsOf($check,0);
                $want = 'Int('.$status[$method].')';
            }
            $read = $method==='assertOk' ? 'responseOk' : 'responseStatus';
            if ($method==='assertOk') $want = 'Bool(true)';
            $actual = $this->invoke($read.'($args[0])',[$response.'.clone()']);
            $detail = $this->assertionDetail($check,$method,$method==='assertStatus' ? $message : null);
            $this->lines[] = 'assert_eq!('.$actual.', '.$want.', '.$detail.');';
            $this->recordCheck();
        }
        return $response;
    }

    // The matcher, which asks PHP itself about what Rust cannot decide.
    private function holds(string $actual, string $method, string $expected, ?string $subject=null): string
    {
        // Keep this in step with Value::holds. Unknown operands may need PHP.
        if (!$this->calls && !match ($method) {
            'toBe','toBeNull','toBeTrue','toBeFalse','toBeString','toBeNumeric','toBeFloat','toBeScalar','toBeObject',
            'toBeTruthy','toBeFalsy','toBeInt','toBeArray','toBeBool','toStartWith','toEndWith','toHaveCount','toBeEmpty','toBeIterable'=>true,
            'toBeGreaterThan','toBeLessThan','toBeGreaterThanOrEqual','toBeLessThanOrEqual'=>
                self::literalOf('int',$subject ?? '') && self::literalOf('int',$expected),
            'toHaveKey'=>self::literalOf('array',$subject ?? ''),
            'toBeIn'=>self::literalOf('array',$expected),
            'toContain'=>self::literalOf('array',$subject ?? '') ||
                (self::literalOf('string',$subject ?? '') && self::literalOf('string',$expected)),
            'toEqual'=>$subject===$expected && ($subject==='Null' || self::literalOf('int',$subject) ||
                self::literalOf('bool',$subject) || self::literalOf('string',$subject)),
            default=>false,
        }) ++$this->calls;
        return $actual.'.holds("'.$method.'", &'.$expected.')?';
    }

    private function membership(string $actual, string $method, string $expected): string
    {
        if ($this->testingApi) return $this->holds($actual,$method,$expected);
        $native = $actual.'.check("'.$method.'", &'.$expected.')?';
        if (!$this->calls) return $native;
        $id = count($this->lines);
        $needle = "_needle_$id";
        $this->lines[] = "let $needle = $expected;";
        if ($method==='toContain') {
            $this->lines[] = 'let _matched = if matches!('.$actual.', Object(_)) || (matches!('.$actual.', Text(_)) && !matches!('.$needle.', Text(_))) {';
            $found = $this->invoke('containsValue($args[0],$args[1])',[$actual.'.clone()',$needle]);
            $this->lines[] = $found.' == Bool(true)';
        } else {
            $this->lines[] = 'let _matched = if !matches!('.$actual.', Array(_)) {';
            $array = $this->invoke('keySubject($args[0])',[$actual.'.clone()']);
            $this->lines[] = $array.'.check("toHaveKey", &'.$needle.')?';
        }
        $this->lines[] = '} else { '.$actual.'.check("'.$method.'", &'.$needle.')? };';
        return '_matched';
    }

    private function fixtureProcess(E\FuncCall $call): string
    {
        if (count($call->args)===5) {
            [$command,$descriptors,$pipes,$cwd,$environment]=argsOf($call,5);
            $pp=new PhpParser\PrettyPrinter\Standard;
            must($command instanceof E\Array_ && count($command->items)===5 &&
                $descriptors instanceof E\Array_ && count($descriptors->items)===2 &&
                $pipes instanceof E\Variable && $pp->prettyPrintExpr($cwd)==='null' &&
                $pp->prettyPrintExpr($environment)==="[...getenv(), 'CACHE_STORE' => 'redis']",
                $call,'isolated lock probe configuration');
            foreach ($command->items as $item) must($item && !$item->key && !$item->byRef && !$item->unpack,$call,'probe argv');
            [$bin,$script,$id,$log,$time]=array_map(static fn($item)=>$item->value,$command->items);
            must($bin instanceof E\ConstFetch && (string)$bin->name==='PHP_BINARY' && $script instanceof E\Variable &&
                $id instanceof E\Cast\String_ && $log instanceof E\Variable && $time instanceof E\Cast\String_ &&
                $this->concurrencyProbes,$call,'indexed lock probe');
            $out=null;
            foreach ($descriptors->items as $i=>$item) {
                must($item && !$item->byRef && !$item->unpack && $item->key instanceof S\Int_ && $item->key->value===$i+1,$call,'probe descriptor');
                if ($item->value instanceof E\ArrayDimFetch) {
                    must(!$out || $pp->prettyPrintExpr($item->value)===$pp->prettyPrintExpr($out),$call,'shared probe stream');
                    $out=$item->value;
                    continue;
                }
                must($item->value instanceof E\Array_ && count($item->value->items)===3,$call,'probe descriptor');
                $file=$item->value->items[1]->value;
                must($file instanceof E\ArrayDimFetch && (!$out || $pp->prettyPrintExpr($file)===$pp->prettyPrintExpr($out)) &&
                    $pp->prettyPrintExpr($item->value)==="['file', ".$pp->prettyPrintExpr($file).", 'a']",$call,'probe output file');
                $out=$file;
            }
            $this->privateTemp=true;
            foreach ($this->concurrencyProbes as $name=>$hash) $this->sourceHashes[$name]=$hash;
            return $this->invoke('FixtureChild::probe('.var_export($this->concurrencyProbes,true).',...$args)',
                array_map($this->value(...),[$script,$id,$log,$time,$out]));
        }
        [$command,$descriptors,$pipes] = argsOf($call,3);
        must($command instanceof E\Array_ && count($command->items)===3 && $descriptors instanceof E\Array_ &&
            $pipes instanceof E\Variable && is_string($pipes->name),$call,'fixture process signature');
        foreach ($command->items as $item) must($item && !$item->key && !$item->unpack && !$item->byRef,$call,'fixture argv');
        [$bin,$option,$code] = array_map(static fn($item)=>$item->value,$command->items);
        must($bin instanceof E\ConstFetch && (string)$bin->name==='PHP_BINARY' &&
            $option instanceof S\String_ && $option->value==='-r',$call,'fixture PHP process');
        $pipe = (bool)$descriptors->items;
        if ($pipe) {
            $item = $descriptors->items[0];
            must(count($descriptors->items)===1 && $item && !$item->unpack && !$item->byRef &&
                $item->key instanceof S\Int_ && $item->key->value===1 && $item->value instanceof E\Array_ &&
                count($item->value->items)===2,$call,'fixture stdout only');
            foreach (['pipe','w'] as $i=>$text) {
                $part = $item->value->items[$i];
                must($part && !$part->byRef && !$part->key && !$part->unpack &&
                    $part->value instanceof S\String_ && $part->value->value===$text,$call,'fixture stdout pipe');
            }
        }
        $script = $code;
        if (called($code,['str_replace'])) {
            [$token,$delay,$script] = argsOf($code,3);
            must($token instanceof S\String_ && $delay instanceof E\Cast\String_,$call,'fixture delay');
        }
        if ($script instanceof S\String_) {
            must(in_array($script->value,['echo getmypid();','sleep(60);'],true),$call,'fixed process fixture');
        } else {
            must($pipe && $script instanceof E\Variable && is_string($script->name) &&
                preg_match('/serverScript$/iD',$script->name),$call,'expected loopback fixture');
        }
        $this->privateTemp = true;
        $pair = $this->invoke('FixtureStreams::child($args[0],'.($pipe?'true':'false').')',[$this->value($code)]);
        $this->assignLocal($pipes->name,$pair.'.get(&Int(1))?');
        return $pair.'.get(&Int(0))?';
    }

    // Keep source scans in the application tree. Recognize the original
    // arguments from syntax, never accept or run a command string.
    private function sourceSearch(E\FuncCall $call): string
    {
        [$command] = argsOf($call,1);
        $relative = $basic = false;
        if (called($command,['sprintf'])) {
            [$format,$pattern,$root] = argsOf($command,3);
            must($format instanceof S\String_ && $format->value==='grep -rln %s %s --include="*.php" 2>/dev/null' &&
                called($root,['escapeshellarg']),$command,'source scan format');
            [$path] = argsOf($root,1);
            must(called($path,['app_path']) && !$path->args,$command,'application source root');
            $basic = true;
        } else {
            $parts = [];
            while ($command instanceof E\BinaryOp\Concat) {
                array_unshift($parts,$command->right);
                $command = $command->left;
            }
            must($command instanceof S\String_ && $command->value==='grep -rlE ' &&
                in_array(count($parts),[2,4],true) && $parts[1] instanceof S\String_,$call,'source scan');
            $pattern = $parts[0];
            if (count($parts)===2) {
                must($parts[1]->value===" --include='*.php' app/ 2>/dev/null",$call,'relative scan');
                $relative = true;
            } else {
                must($parts[1]->value===" --include='*.php' " && called($parts[2],['escapeshellarg']) &&
                    $parts[3] instanceof S\String_ && $parts[3]->value===' 2>/dev/null',$call,'absolute scan');
                [$base] = argsOf($parts[2],1);
                must(called($base,['base_path']),$call,'application scan');
                [$path] = argsOf($base,1);
                must($path instanceof S\String_ && $path->value==='app',$call,'application source path');
            }
        }
        must(called($pattern,['escapeshellarg']),$call,'quoted pattern');
        [$expr] = argsOf($pattern,1);
        return $this->invoke('applicationSearch($args[0],'.($relative?'true':'false').','.($basic?'true':'false').')',
            [$this->value($expr)]);
    }

    // A helper that stays in PHP can return the path, so its origin is not visible here. The test then
    // gets a temporary directory of its own, and TemporaryFiles::check accepts only paths in it.
    private function temporaryPath(PhpParser\Node $x, string $action): void
    {
        if ($this->testingApi) $this->privateTemp = $this->hasTemporaryFile = true;
        must($this->hasTemporaryFile,$x,"$action outside temporary fixture");
    }

    // A function of the project that takes the page writes where the project says, as it does with Pest.
    private function writesItself(): bool
    {
        return $this->drivesPage() && $this->expanding && !$this->hasTemporaryFile;
    }

    private ?bool $isOrdered = null; // whether the page's answers of this expression have to be lines of their own

    private function value($x): string
    {
        // Calls issued from here on belong to the block that evaluates this expression.
        $floor=$this->fuseFloor;
        $this->fuseFloor=count($this->lines);
        $isOrdered = $this->isOrdered;
        $this->isOrdered ??= $this->browser && $x instanceof E && $this->mayInline($x);
        try {
            $code=$this->lowerValue($x);
            // The evaluator sees only the step: one that is kept says so.
            return $x instanceof E && $x->getAttribute('isKept') ? $this->invoke('($kept = $args[0])',[$code]) : $code;
        } finally {
            $this->fuseFloor=$floor;
            $this->isOrdered = $isOrdered;
        }
    }

    // What of a lazy collection gives another one, which asks the database once it is read, as in unit/backend.rs.
    private const LAZY = [
        'chunk','chunkBy','chunkWhile','collapse','collapseWithKeys','combine','concat','countBy','crossJoin','diff','diffAssoc',
        'diffAssocUsing','diffKeys','diffKeysUsing','diffUsing','dot','duplicates','duplicatesStrict','each','eachSpread','ensure','except',
        'filter','flatMap','flatten','flip','forPage','groupBy','intersect','intersectAssoc','intersectAssocUsing','intersectByKeys',
        'intersectUsing','keyBy','keys','map','mapInto','mapSpread','mapToDictionary','mapToGroups','mapWithKeys','merge','mergeRecursive',
        'multiply','nth','only','pad','pluck','reject','remember','replace','replaceRecursive','reverse','select','shuffle','skip',
        'skipUntil','skipWhile','slice','sliding','sort','sortBy','sortByDesc','sortDesc','sortKeys','sortKeysDesc','sortKeysUsing','split',
        'splitIn','take','takeUntil','takeUntilTimeout','takeWhile','tap','tapEach','throttle','undot','union','unique','uniqueStrict',
        'values','withHeartbeat','zip',
    ];

    // Marks what a variable keeps of a query that is read later, in each branch that gives one.
    private function markLazy(E $x): void
    {
        if ($x instanceof E\Ternary || $x instanceof E\BinaryOp\Coalesce) {
            foreach ($x instanceof E\Ternary ? [$x->if ?? $x->cond,$x->else] : [$x->left,$x->right] as $branch) $this->markLazy($branch);
            return;
        }
        for ($call=$x; ($call instanceof E\MethodCall || $call instanceof E\NullsafeMethodCall || $call instanceof E\StaticCall) && $call->name instanceof Identifier; $call=$call->var) {
            $name=(string)$call->name;
            if (in_array($name,['cursor','lazy','lazyById'],true)) {
                $call->setAttribute('isKept',true);
                return;
            }
            if ($call instanceof E\StaticCall || !str_starts_with($name,'where') && !in_array($name,self::LAZY,true)) return;
        }
    }

    private function lowerValue($x): string
    {
        if ($this->browser && $x instanceof E) {
            if (($given=$this->projectValue($x))!==null) return $given;
            if ($step=$x->getAttribute('pollStep')) {
                $this->browser->pollsFixture=true;
                // Compile the service call inside the retry loop, never in the
                // prelude that computes arguments before the first observation.
                $start=count($this->lines);
                $result=$this->value($step);
                return '{ '.implode(' ',array_splice($this->lines,$start)).' '.$result.' }';
            }
            // A role can be the argument of a fixture helper. Materialize
            // it here, before evaluating any subsequent arguments.
            if (browserContextCall($x) && (string)$x->name!=='browsingAsGuest' && str_starts_with((string)$x->name,'browsingAs')) {
                must(in_array(getenv('LARAVEL_TEST_ROLE_MODELS'),['before','1'],true),
                    $x,'role expression requires a fixture model');
                $local='@role:'.count($this->lines);
                $this->caseStatement(new T\Expression(new E\Assign(new E\Variable($local),$x)));
                must(isset($this->variables[$local]),$x,'role did not return a model');
                $result=$this->localValue($local);
                unset($this->variables[$local]);
                return $result;
            }
            if ($this->browser->readsVisit($x)) {
                $page=new E\Variable('@visit:'.count($this->lines));
                $this->caseStatement(new T\Expression(new E\Assign($page,$x->var)));
                $x=clone $x;
                $x->var=$page;
            }
            if (($value=$this->browser->value($x,$this->value(...),$this->invoke(...),$this->lines))!==null) {
                if (!$this->isOrdered || !str_contains($value,'.await')) return $value;
                // What Rust writes for a method comes before this expression, and the page answers before the method moves it.
                $read = '_read_'.count($this->lines);
                $this->lines[] = "let $read = $value;";
                return $read;
            }
        }
        if ($this->browserPage && called($x,['visit'])) return $this->pageVisit($x);
        if ($this->browserPage && $x->hasAttribute('pagePause')) return $this->invoke('BrowserPage::pause($args[0])',[$this->value(argsOf($x,1)[0])]);
        if ($this->browserPage && $x instanceof E\MethodCall && $x->name instanceof Identifier && !$x->isFirstClassCallable() &&
            in_array((string)$x->name,self::PAGE_CHECKS,true) && !($x->var instanceof E\Variable && $x->var->name==='this')) return $this->pageCheck($x);
        if ($this->browserPage && $this->ownCheck($x)) return $this->pageHelper($x);
        if (called($x,['config']) && count($x->args)===1 && ($settings=$x->args[0]->value ?? null) instanceof E\Array_ &&
            count($settings->items)===1 && ($disk=$settings->items[0]) && $disk->key instanceof S\String_ &&
            preg_match('/^filesystems\.disks\.[a-z0-9_]+$/D',$disk->key->value) && $disk->value instanceof E\Array_) {
            $entries=[];
            foreach ($disk->value->items as $item) {
                if (!$item || !$item->key instanceof S\String_ || $item->byRef || $item->unpack) break;
                $entries[$item->key->value]=$item->value;
            }
            if (isset($entries['key'],$entries['secret']) && called($entries['key'],['env']) && called($entries['secret'],['env'])) {
                $values=[];
                foreach ($entries as $key=>$entry) {
                    if ($key==='key' || $key==='secret') {
                        [$var,$default]=argsOf($entry,2);
                        must($var instanceof S\String_ && $default instanceof S\String_ &&
                            preg_match('/^[A-Z][A-Z_0-9]*_MINIO_'.strtoupper($key).'$/D',$var->value),
                            $entry,'local storage environment');
                        $values[$key]='\env('.var_export($var->value,true).','.var_export($default->value,true).')';
                    } else {
                        if ($entry instanceof E\ConstFetch) $entry=$this->constants[(string)$entry->name] ?? $entry;
                        must($entry instanceof S\String_ || ($entry instanceof E\ConstFetch &&
                            (string)$entry->name==='true'),$entry,'local storage literal');
                        $values[$key]=$entry instanceof S\String_ ? var_export($entry->value,true) : 'true';
                    }
                }
                must(count($entries)===count($disk->value->items) && ($values['endpoint'] ?? null)==="'http://127.0.0.1:9000'" &&
                    ($values['driver'] ?? null)==="'s3'" && str_ends_with($values['bucket'] ?? '',"-test'") &&
                    !array_diff(array_keys($entries),['key','secret','region','endpoint','driver','bucket','root','use_path_style_endpoint']),
                    $x,'local storage test disk');
                $pairs=[];
                foreach ($values as $key=>$value) $pairs[]=var_export($key,true).'=>'.$value;
                return $this->invoke('\config(['.var_export($disk->key->value,true).'=>['.implode(',',$pairs).']])',[]);
            }
        }
        if ($x instanceof E\Assign && ($x->var instanceof E\PropertyFetch ||
            ($x->var instanceof E\ArrayDimFetch && !$x->var->dim && $x->var->var instanceof E\PropertyFetch))) {
            $append=$x->var instanceof E\ArrayDimFetch;
            $target=$append ? $x->var->var : $x->var;
            must($target->var instanceof E\Variable && $target->name instanceof Identifier,$target,'property assignment');
            return $this->invoke('($args[0]->'.$target->name.($append?'[]':'').'=$args[1])',
                [$this->value($target->var),$this->value($x->expr)]);
        }
        if ($x instanceof E\FuncCall && $x->getAttribute('localHealth')) return 'Bool(local_store_unavailable())';
        if ($x instanceof E\Closure && ($race=$x->getAttribute('lockRace'))) {
            $this->privateTemp=true;
            return $this->invoke('lockRace(...$args)',[$this->callback($x),...array_map($this->value(...),$race)]);
        }
        if (called($x,['tap']) && count($x->args)===2 &&
            ($fn=$x->args[1]->value ?? null) instanceof E\Closure && count($fn->params)===1 &&
            $fn->params[0]->byRef && !$fn->params[0]->type && !$fn->params[0]->variadic &&
            !$fn->params[0]->attrGroups && !$fn->params[0]->default && !$fn->uses &&
            !$fn->returnType && !$fn->attrGroups && !$fn->byRef && count($fn->stmts)===1 &&
            $fn->stmts[0] instanceof T\Unset_ && count($fn->stmts[0]->vars)===1) {
            [$input] = argsOf($x,2);
            $offset = $fn->stmts[0]->vars[0];
            $path = '';
            while ($offset instanceof E\ArrayDimFetch && ($offset->dim instanceof S\String_ ||
                $offset->dim instanceof S\Int_)) {
                $path = '['.var_export($offset->dim->value,true).']'.$path;
                $offset = $offset->var;
            }
            must($path!=='' && $offset instanceof E\Variable &&
                $offset->name===$fn->params[0]->var->name,$fn,'tap input path');
            return $this->invoke('(static function(array $v) { unset($v'.$path.'); return $v; })($args[0])',
                [$this->value($input)]);
        }
        if ($x instanceof E\Assign && $x->var instanceof E\Variable && is_string($x->var->name)) {
            $this->statement(new T\Expression($x));
            return $this->localValue($x->var->name);
        }
        // An error thrown by the test itself comes from the generated file: name the test, as PHP does.
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier && (string)$x->name==='getFile' && !$x->args &&
            $x->var instanceof E\Variable && $this->sourcePath && ($source=realpath($this->sourcePath)))
            return $this->invoke('throwingFile($args[0]->getFile(),$args[1])',[$this->value($x->var),$this->value(new S\String_($source))]);
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier &&
            in_array((string)$x->name,['getData','getDataFields','saveAs'],true)) {
            $save = (string)$x->name==='saveAs';
            $pdf = $save && $x->var instanceof E\MethodCall && $x->var->name instanceof Identifier &&
                (string)$x->var->name==='compress' ? $x->var->var : ($save ? null : $x->var);
            if ($pdf instanceof E\New_ && $pdf->class instanceof Name &&
                ($this->imports[strtolower((string)$pdf->class)] ?? null)==='mikehaertl\\pdftk\\Pdf') {
                [$source] = argsOf($pdf,1);
                $this->privateTemp = true;
                $inputs = [$this->value($source)];
                if ($save) {
                    [$compress] = argsOf($x->var,1);
                    must($compress instanceof E\ConstFetch && (string)$compress->name==='false',$x,'PDF compression option');
                    [$output] = argsOf($x,1);
                    $inputs[] = $this->value($output);
                } else argsOf($x,0);
                return $this->invoke('TemporaryFiles::pdf("'.$x->name.'",...$args)',$inputs);
            }
        }
        if (called($x,['date_default_timezone_set'])) {
            [$zone] = argsOf($x,1);
            $this->privateTemp = true;
            return $this->invoke('FixtureEnvironment::timezone($args[0])',[$this->value($zone)]);
        }
        if (called($x,['setlocale'])) {
            $args = argsOf($x,count($x->args));
            $category = array_shift($args);
            must($category instanceof E\ConstFetch && (string)$category->name==='LC_NUMERIC' && $args,
                $x,'numeric locale required');
            $this->privateTemp = true;
            return $this->invoke('FixtureEnvironment::numericLocale(...$args)',array_map($this->value(...),$args));
        }
        if (called($x,['str_replace','str_ireplace']) && count($x->args)===4) {
            [$from,$to,$subject,$count]=argsOf($x,4);
            must($count instanceof E\Variable && is_string($count->name),$x,'replacement count');
            $pair=$this->invoke('(static function($a,$b,$c){$s=\\'.$x->name.'($a,$b,$c,$n);return [$s,$n];})(...$args)',
                [$this->value($from),$this->value($to),$this->value($subject)]);
            $this->assignLocal($count->name,$pair.'.get(&Int(1))?');
            return $pair.'.get(&Int(0))?';
        }
        if (called($x,['print_r']) && count($x->args)===2 &&
            ($x->args[1]->value ?? null) instanceof E\ConstFetch && (string)$x->args[1]->value->name==='true')
            return $this->call('\print_r',$x);
        if (called($x,['set_error_handler'])) {
            $args=argsOf($x,count($x->args));
            $handler=$args[0] ?? null;
            must($handler instanceof E\Closure && count($args)<=2,$x,'scoped error handler');
            $level=$args[1] ?? new E\ConstFetch(new Name('E_ALL'));
            $mask=(new PhpParser\PrettyPrinter\Standard)->prettyPrintExpr($level);
            must(in_array($mask,['E_ALL','E_DEPRECATED','E_WARNING','E_NOTICE','E_WARNING | E_NOTICE'],true),
                $x,'scoped error levels');
            $this->privateTemp=true;
            return $this->invoke('FixtureEnvironment::trap($args[0],'.$mask.')',[$this->value($handler)]);
        }
        if (called($x,['restore_error_handler'])) {
            argsOf($x,0);
            return $this->invoke('FixtureEnvironment::restoreHandler()',[]);
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier && (string)$x->name==='call' &&
            $x->var instanceof E\Closure && !$x->var->params && !$x->var->uses && !$x->var->static &&
            count($x->var->stmts)===1 && ($ret=$x->var->stmts[0]) instanceof T\Return_ &&
            $ret->expr instanceof E\BinaryOp\Coalesce && ($index=$ret->expr->left) instanceof E\ArrayDimFetch &&
            $index->var instanceof E\StaticPropertyFetch && $index->var->class instanceof Name &&
            (string)$index->var->class==='static' && $index->var->name instanceof PhpParser\Node\VarLikeIdentifier &&
            (string)$index->var->name==='resolvedInstance' && $index->dim instanceof S\String_ &&
            $ret->expr->right instanceof E\ConstFetch && (string)$ret->expr->right->name==='null') {
            [$obj]=argsOf($x,1);
            must($obj instanceof E\New_ && !$obj->args && $obj->class instanceof T\Class_ &&
                $obj->class->extends && $this->name($obj->class->extends,true)==='\Illuminate\Support\Facades\Facade' &&
                count($obj->class->stmts)===1 && ($getter=$obj->class->getMethod('getFacadeAccessor')) &&
                $getter->isStatic() && count($getter->stmts)===1 && $getter->stmts[0] instanceof T\Return_ &&
                $getter->stmts[0]->expr instanceof S\String_ && $getter->stmts[0]->expr->value===$index->dim->value,
                $x,'facade cache accessor');
            return $this->invoke('((new \ReflectionProperty(\Illuminate\Support\Facades\Facade::class,"resolvedInstance"))->getValue()[$args[0]] ?? null)',
                [$this->value($index->dim)]);
        }
        if (called($x,['stream_socket_server'])) {
            [$endpoint]=argsOf($x,1);
            must($endpoint instanceof S\String_ && $endpoint->value==='tcp://127.0.0.1:0',$x,'ephemeral loopback fixture');
            return $this->invoke('FixtureStreams::listener()',[]);
        }
        if (called($x,['stream_socket_get_name'])) {
            [$stream,$remote]=argsOf($x,2);
            must($remote instanceof E\ConstFetch && (string)$remote->name==='false',$x,'local listener name');
            return $this->invoke('stream_socket_get_name(FixtureStreams::check($args[0]),false)',[$this->value($stream)]);
        }
        if (called($x,['posix_kill']) && $this->hasTemporaryFile) {
            [$pid,$signal]=argsOf($x,2);
            must($signal instanceof S\Int_ && $signal->value===0 && $pid instanceof E\Variable,$x,'child status only');
            return $this->invoke('($args[0]>0 && posix_kill($args[0],0))',[$this->value($pid)]);
        }
        if (called($x,['chdir']) && $this->hasTemporaryFile) {
            [$path]=argsOf($x,1);
            $this->privateTemp=true;
            return $this->invoke('TemporaryFiles::changeDirectory($args[0])',[$this->value($path)]);
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier && (string)$x->name==='ftruncate' &&
            $x->var instanceof E\New_ && $x->var->class instanceof Name && $this->name($x->var->class,true)==='\SplFileObject') {
            [$path,$mode]=argsOf($x->var,2);
            [$bytes]=argsOf($x,1);
            must($mode instanceof S\String_ && $mode->value==='r+',$x,'test disk file mode');
            $this->fakeDisk=true;
            return $this->invoke('(new \SplFileObject(testDiskPath($args[0]),"r+"))->ftruncate($args[1])',
                [$this->value($path),$this->value($bytes)]);
        }
        if (called($x,['storage_path']) && count($x->args)===1 && ($dir=$x->args[0]->value) instanceof S\String_ &&
            preg_match('~^app/[a-z0-9_-]+$~D',$dir->value) && ($x->getAttribute('reportOutput') || str_ends_with($dir->value,'-live'))) {
            $this->privateTemp=$this->hasTemporaryFile=true;
            return $this->invoke('TemporaryFiles::directory()."/".basename($args[0])',[$this->value($dir)]);
        }
        if (called($x,['simplexml_load_file'])) {
            [$file] = argsOf($x,1);
            return $this->invoke('simplexml_load_string(readLocalFile($args[0]),"SimpleXMLElement",LIBXML_NONET)',[$this->value($file)]);
        }
        if (called($x,['chmod']) && $this->hasTemporaryFile && ($x->args[1]->value->value ?? null)===0755) {
            [$file,$mode] = argsOf($x,2);
            must($mode instanceof S\Int_ && $mode->value===0755,$x,'fixture executable mode');
            return $this->invoke('FixtureEnvironment::executable($args[0])',[$this->value($file)]);
        }
        if ($x instanceof E\New_ && $x->class instanceof Name &&
            ($this->imports[strtolower((string)$x->class)] ?? null)==='Symfony\\Component\\Process\\Process') {
            // Asking git about the repository changes nothing: it runs as in PHP.
            if (count($x->args)===2 && ($command=$x->args[0]->value ?? null) instanceof E\Array_ && count($command->items)>2 &&
                ($command->items[0]?->value->value ?? null)==='git' && ($command->items[1]?->value->value ?? null)==='check-ignore' &&
                !array_filter($command->items,static fn($item)=>!$item || $item->unpack || $item->key || $item->byRef)) {
                return $this->invoke('new \\Symfony\\Component\\Process\\Process($args[0],$args[1])',array_map($this->value(...),argsOf($x,2)));
            }
            [$command] = argsOf($x,1);
            if ($command instanceof E\StaticCall && $command->class instanceof Name &&
                str_starts_with($this->name($command->class),'\\App\\') && $command->name instanceof Identifier &&
                (string)$command->name==='isolatedCommand') {
                [$probe] = argsOf($command,2);
                must($probe instanceof E\Array_ && count($probe->items)===1 && !$probe->items[0]->key &&
                    !$probe->items[0]->unpack && !$probe->items[0]->byRef &&
                    $probe->items[0]->value instanceof S\String_ && $probe->items[0]->value->value==='/usr/bin/env',
                    $command,'isolated environment probe');
                $this->privateTemp = true;
                return $this->invoke('FixtureEnvironment::probe($args[0])',[$this->value($command)]);
            }
            must($command instanceof E\Array_ && $command->items,$x,'literal fixture command');
            foreach ($command->items as $item) must($item && !$item->unpack && !$item->key && $item->value instanceof S\String_,$x,'literal argument');
            return $this->invoke('FixtureEnvironment::process($args[0])',[$this->value($command)]);
        }
        if (called($x,['proc_open'])) return $this->fixtureProcess($x);
        if (called($x,['proc_close','proc_get_status','proc_terminate'])) {
            [$process] = argsOf($x,1);
            $method = ['proc_close'=>'close','proc_get_status'=>'status','proc_terminate'=>'terminate'][(string)$x->name];
            return $this->invoke('FixtureChild::checked($args[0])->'.$method.'()',[$this->value($process)]);
        }
        if (called($x,['shell_exec'])) return $this->sourceSearch($x);
        if (called($x,['debug_backtrace'])) {
            [$flags] = argsOf($x,1);
            must($flags instanceof E\ConstFetch && (string)$flags->name==='DEBUG_BACKTRACE_IGNORE_ARGS' &&
                !isset($this->constants['DEBUG_BACKTRACE_IGNORE_ARGS']),$x,'argument-free trace required');
            return $this->invoke('array_map(static fn($frame)=>array_diff_key($frame,["args"=>true,"object"=>true]),debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS))',[]);
        }
        if (called($x,['env']) && ($x->args[0]->value ?? null) instanceof E\Variable &&
            count($x->args)<=2) {
            $args=argsOf($x,count($x->args));
            return $this->invoke('(preg_match("/^(PC_[A-Z_]+|[A-Z_]+_LIVE_[A-Z_]+)$/D",$args[0]) ? \env(...$args) : throw new \LogicException("Expected test input name"))',
                array_map($this->value(...),$args));
        }
        if (called($x,['env']) && count($x->args)===2 && ($key=$x->args[0]->value) instanceof S\String_ &&
            preg_match('/^([A-Z]+)_(TOKEN|CODE|URL)$/D',$key->value,$m) &&
            called($x->args[1]->value,['config']) && ($setting=$x->args[1]->value->args[0]->value ?? null) instanceof S\String_ &&
            $setting->value==='plugins.'.strtolower($m[1].'.'.$m[2])) {
            argsOf($x,2);
            argsOf($x->args[1]->value,1);
            return $this->invoke('FixtureEnvironment::option($args[0],$args[1])',[$this->value($key),$this->value($setting)]);
        }
        if (called($x,['env']) && ($x->args[0]->value ?? null) instanceof S\String_ &&
            preg_match('/^(HOME|PC_[A-Z_]+|[A-Z0-9_]+_LIVE_(TEST|AI|DRY_RUN|PROVINCES|DRIVER_PROFILES|EFFECT_DATE|STRATEGY|MAX_FIXTURES))$/D',$x->args[0]->value->value))
            return $this->call('\env',$x);
        if (called($x,['is_string']) && count($x->args)===1 && called($x->args[0]->value ?? null,['env']) &&
            count($x->args[0]->value->args)===1 && ($key=$x->args[0]->value->args[0]->value ?? null) instanceof S\String_ &&
            preg_match('/^[A-Z][A-Z0-9_]*$/D',$key->value)) {
            argsOf($x,1);
            argsOf($x->args[0]->value,1);
            return $this->invoke('is_string(\env($args[0]))',[$this->value($key)]);
        }
        if (called($x,['getenv'])) {
            [$key] = argsOf($x,1);
            if ($key instanceof S\String_ && (preg_match('/^[A-Z0-9_]+_TEST_SECRET$/D',$key->value) ||
                in_array($key->value,['CODEX_HOME','ALL_PROXY'],true)) && $key->getAttribute('restoreOnly'))
                return $this->invoke('FixtureEnvironment::reserve($args[0])',[$this->value($key)]);
            must($key instanceof E\Variable || ($key instanceof S\String_ && preg_match('/^[A-Za-z][A-Za-z0-9_]*$/D',$key->value)),$key,'fixture variable');
            return $this->invoke('FixtureEnvironment::read($args[0])',[$this->value($key)]);
        }
        if ($x instanceof E\ArrayDimFetch && $x->var instanceof E\Variable && $x->var->name==='_SERVER' && $x->dim) {
            return $this->invoke('$_SERVER[FixtureEnvironment::key($args[0])] ',[$this->value($x->dim)]);
        }
        if (called($x,['array_intersect_key']) && ($x->args[0]->value ?? null) instanceof E\Variable &&
            in_array($x->args[0]->value->name,['_SERVER','_ENV'],true) && ($x->args[1]->value ?? null) instanceof E\Variable) {
            [$bag,$keys] = argsOf($x,2);
            return $this->invoke('FixtureEnvironment::snapshot("'.$bag->name.'",$args[0])',[$this->value($keys)]);
        }
        if (called($x,['array_key_exists']) && ($x->args[1]->value ?? null) instanceof E\Variable && in_array($x->args[1]->value->name,['_SERVER','_ENV'],true)) {
            [$key] = argsOf($x,2);
            return $this->invoke('array_key_exists(FixtureEnvironment::key($args[0]),$'.$x->args[1]->value->name.')',[$this->value($key)]);
        }
        if ($x instanceof E\Variable && in_array($x->name,['_SERVER','_ENV'],true)) {
            return $this->invoke('FixtureEnvironment::snapshot("'.$x->name.'")',[]);
        }
        if (called($x,['fwrite']) && ($x->args[0]->value ?? null) instanceof E\ConstFetch &&
            (string)$x->args[0]->value->name==='STDERR') {
            [,$message] = argsOf($x,2);
            return $this->invoke('fwrite(\\STDERR,$args[0])',[$this->value($message)]);
        }
        if (called($x,['array_push']) && ($x->args[1]->unpack ?? false)) {
            must(count($x->args)===2 && $x->args[1]->unpack && !$x->args[0]->byRef && !$x->args[0]->name &&
                !$x->args[0]->unpack && $x->args[0]->value instanceof E\Variable,$x,'array push spread');
            $name = $x->args[0]->value->name;
            $value = $this->invoke('(static function ($array,$items) { array_push($array,...$items); return $array; })(...$args)',
                [$this->value($x->args[0]->value),$this->value($x->args[1]->value)]);
            $this->assignLocal($name,$value.'.clone()');
            return $this->invoke('count($args[0])',[$value.'.clone()']);
        }
        // A service helper can pass a typed argument to a private method on its receiver.
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier && (string)$x->name==='call' &&
            ($fn=$x->var) instanceof E\ArrowFunction && !$fn->static && count($fn->params)===1 &&
            ($body=$fn->expr) instanceof E\MethodCall && $body->var instanceof E\Variable &&
            $body->var->name==='this' && $body->name instanceof Identifier) {
            [$object,$input]=argsOf($x,2);
            [$arg]=argsOf($body,1);
            $param=$fn->params[0];
            must(!$fn->byRef && !$fn->attrGroups && !$fn->returnType && !$param->byRef &&
                !$param->variadic && !$param->default && !$param->attrGroups &&
                $arg instanceof E\Variable && $arg->name===$param->var->name &&
                ($param->type instanceof Name || $param->type instanceof Identifier),$fn,'bound service parameter');
            $type=$param->type instanceof Name ? $this->name($param->type,true) : (string)$param->type;
            return $this->invoke('(fn('.$type.' $value) => $this->'.$body->name.
                '($value))->call($args[0],$args[1])',[$this->value($object),$this->value($input)]);
        }
        // A queued job from an older deployment may be missing an option.
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier && (string)$x->name==='call' &&
            ($fn=$x->var) instanceof E\Closure && !$fn->static && !$fn->byRef && !$fn->params && !$fn->uses &&
            !$fn->attrGroups && count($fn->stmts)===1 && $fn->stmts[0] instanceof T\Unset_ &&
            count($fn->stmts[0]->vars)===1 && ($slot=$fn->stmts[0]->vars[0]) instanceof E\ArrayDimFetch &&
            $slot->dim instanceof S\String_ && $slot->var instanceof E\PropertyFetch &&
            $slot->var->var instanceof E\Variable && $slot->var->var->name==='this' &&
            $slot->var->name instanceof Identifier && (string)$slot->var->name==='options') {
            [$job]=argsOf($x,1);
            return $this->invoke('(function($key){if (!$this instanceof \Illuminate\Contracts\Queue\ShouldQueue) '.
                'throw new \LogicException("Expected a job"); unset($this->options[$key]);})->call($args[0],$args[1])',
                [$this->value($job),$this->value($slot->dim)]);
        }
        if (($bound=$this->boundCall($x))!==null) return $bound;
        if (($bound=$this->boundCommand($x))!==null) return $bound;
        // A rebound arrow reads the receiver's private state, not the Pest test object.
        // Keep the property read in PHP's bound scope and lower the rest as usual.
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier && (string)$x->name==='call' &&
            $x->var instanceof E\ArrowFunction && !$x->var->static && !$x->var->params && count($x->args)===1) {
            $fn = $x->var;
            [$object] = argsOf($x,1);
            must(!$fn->params && !$fn->byRef && !$fn->attrGroups,$fn,'bound arrow');
            // get_object_vars depends on the receiver's class scope. Calling it
            // from the test context would silently omit non-public properties.
            if (called($fn->expr,['get_object_vars']) && count($fn->expr->args)===1 &&
                ($fn->expr->args[0]->value ?? null) instanceof E\Variable &&
                $fn->expr->args[0]->value->name==='this' &&
                (!$fn->returnType || ($fn->returnType instanceof Identifier && (string)$fn->returnType==='array'))) {
                argsOf($fn->expr,1);
                return $this->invoke('(fn(): array => get_object_vars($this))->call($args[0])',[$this->value($object)]);
            }
            // Helpers often bind the current test object to call public test methods.
            // Evaluate the receiver once, even when a nested call uses it twice.
            if ($object instanceof E\Variable && $object->name==='test' &&
                $fn->expr instanceof E\MethodCall && !($fn->expr->var instanceof E\PropertyFetch)) {
                $finder = new PhpParser\NodeFinder;
                $nodes = $finder->find($fn->expr,static fn($n)=>$n instanceof E\Variable && $n->name==='this');
                $methods = $finder->find($fn->expr,static fn($n)=>$n instanceof E\MethodCall &&
                    $n->var instanceof E\Variable && $n->var->name==='this');
                must($nodes && count($methods)===count($nodes) &&
                    !$finder->findFirst($fn->expr,static fn($n)=>$n instanceof E\Closure || $n instanceof E\ArrowFunction),
                    $fn,'bound test method');
                $receiver = $this->value($object);
                $visitor = new PhpParser\NodeTraverser(new class($receiver) extends PhpParser\NodeVisitorAbstract {
                    public function __construct(private string $receiver) {}
                    public function enterNode(PhpParser\Node $node): ?PhpParser\Node
                    {
                        if ($node instanceof E\Variable && $node->name==='this')
                            return new E\Variable('bound',['rustReceiver'=>$this->receiver.'.clone()']);
                        return clone $node;
                    }
                });
                return $this->functionResult($fn,$visitor->traverse([$fn->expr])[0]);
            }
            $node = $fn->expr;
            while ($node instanceof E\BinaryOp\Coalesce || $node instanceof E\ArrayDimFetch ||
                ($node instanceof E\MethodCall && !$node->args)) {
                $node = $node instanceof E\BinaryOp\Coalesce ? $node->left : $node->var;
            }
            $variables = (new PhpParser\NodeFinder)->findInstanceOf($fn->expr,E\Variable::class);
            if ($node instanceof E\PropertyFetch && $node->name instanceof Identifier &&
                $node->var instanceof E\Variable && $node->var->name==='this' && $variables===[$node->var]) {
                $read = $this->invoke('(fn() => $this->'.$node->name.')->call($args[0])',[$this->value($object)]);
                $visitor = new PhpParser\NodeTraverser(new class($node,$read) extends PhpParser\NodeVisitorAbstract {
                    public function __construct(private E $target,private string $read) {}
                    public function enterNode(PhpParser\Node $node): ?PhpParser\Node
                    {
                        if ($node===$this->target) return new E\Variable('bound',['rustReceiver'=>$this->read]);
                        return clone $node;
                    }
                });
                return $this->functionResult($fn,$visitor->traverse([$fn->expr])[0]);
            }
        }
        if ($x instanceof E\FuncCall && $x->name instanceof E\StaticCall && $x->name->class instanceof Name &&
            ($x->name->args[0]->value->static ?? false) && (string)$x->name->class==='Closure' && (string)$x->name->name==='bind' && !$x->args) {
            [$fn,$object,$scope] = argsOf($x->name,3);
            must($fn instanceof E\ArrowFunction && !$fn->params && !$fn->byRef && !$fn->attrGroups &&
                $scope instanceof E\ClassConstFetch && $scope->class instanceof Name && (string)$scope->name==='class',$x,'bound arrow');
            $body = $fn->expr;
            if ($body instanceof E\PropertyFetch && $body->var instanceof E\Variable && $body->var->name==='this' &&
                $body->name instanceof Identifier && !$fn->static) {
                $class = $this->name($scope->class);
                $raw = $this->invoke('\\Closure::bind(fn()=>$this->'.$body->name.',$args[0],'.$class.'::class)()',[$this->value($object)]);
            } else {
                must($body instanceof E\StaticCall && $body->class instanceof Name && $fn->static &&
                    (string)$body->class===(string)$scope->class && $body->name instanceof Identifier &&
                    $object instanceof E\ConstFetch && (string)$object->name==='null',$fn,'bound static method');
                $class = $this->name($scope->class);
                $raw = $this->call('\\Closure::bind(static fn(...$values)=>'.$class.'::'.$body->name.'(...$values),null,'.$class.'::class)',$body);
            }
            return $this->checkedType($fn->returnType,$raw);
        }
        if (called($x,['throw_if','throw_unless','function_exists'])) return $this->call('\\'.$x->name,$x);
        if (called($x,['serialize']) && count($x->args)===1 && ($new=$x->args[0]->value ?? null) instanceof E\New_ &&
            $new->class instanceof Name && str_starts_with($this->name($new->class,true),'\\App\\Jobs\\')) {
            argsOf($x,1);
            return $this->invoke('FixtureJobs::remember($args[0])',[$this->value($new)]);
        }
        if (called($x,['unserialize'])) {
            [$payload] = argsOf($x,1);
            if (called($payload,['base64_decode']) && count($payload->args)===1 &&
                ($field=$payload->args[0]->value ?? null) instanceof E\ArrayDimFetch &&
                $field->dim instanceof S\String_ && $field->dim->value==='options')
                return $this->invoke('unserialize($args[0],["allowed_classes"=>false])',[$this->value($payload)]);
            if (called($payload,['serialize'])) {
                [$object] = argsOf($payload,1);
                return $this->invoke('unserialize(serialize($args[0]))',[$this->value($object)]);
            }
            if ($payload instanceof E\Variable && $payload->getAttribute('localJobClass'))
                return $this->invoke('FixtureJobs::restore($args[0],$args[1])',
                    [$this->value($payload),$this->value($payload->getAttribute('localJobClass'))]);
            if ($payload instanceof E\Variable && ($job=$payload->getAttribute('legacyJob')))
                return $this->invoke('(is_subclass_of($args[1],\Illuminate\Contracts\Queue\ShouldQueue::class) ? unserialize($args[0],["allowed_classes"=>[$args[1]]]) : throw new \LogicException("expected queued job"))',
                    [$this->value($payload),$this->value($job)]);
            if ($payload instanceof E\Variable && $payload->getAttribute('jobRevision'))
                return $this->invoke('FixtureJobs::revision($args[0])',[$this->value($payload)]);
            // A payload the test itself built, such as one that an earlier version of a class wrote.
            if ($payload instanceof E\Variable) return $this->invoke('unserialize($args[0])',[$this->value($payload)]);
            must($payload instanceof E\ArrayDimFetch && $payload->var instanceof E\PropertyFetch &&
                (string)$payload->var->name==='chained',$x,'expected serialized queued job');
            return $this->invoke('unserialize($args[0],["allowed_classes"=>array_values(array_filter(get_declared_classes(),static fn($class)=>is_subclass_of($class,\\Illuminate\\Contracts\\Queue\\ShouldQueue::class)))])',[$this->value($payload)]);
        }
        // PendingDispatch submits in its destructor. Release it before the next assertion.
        if (called($x,['dispatch']) || ($x instanceof E\MethodCall && called($x->var,['dispatch']) &&
            $x->name instanceof Identifier && in_array((string)$x->name,['delay','onConnection'],true))) {
            $chain = $x instanceof E\MethodCall;
            [$job] = argsOf($chain ? $x->var : $x,1);
            $values = [$this->value($job)];
            if ($chain) $values[] = $this->value(argsOf($x,1)[0]);
            return $this->invoke('(static function ($args) { \\dispatch($args[0])'.
                ($chain ? '->'.$x->name.'($args[1])' : '').'; })($args)',$values);
        }
        if (called($x,['ini_set'])) {
            [$option,$setting] = argsOf($x,2);
            must($option instanceof S\String_ && $option->value==='default_socket_timeout',$x,'unsupported ini setting');
            $this->privateTemp = true;
            return $this->invoke('\\ini_set("default_socket_timeout",$args[0])',[$this->value($setting)]);
        }
        if ($x instanceof E\Assign && $x->var instanceof E\ArrayDimFetch && $x->var->var instanceof E\Variable &&
            $x->var->dim instanceof E\Variable && $x->expr instanceof E\Variable &&
            isset($this->references[$x->var->var->name]) && $x->var->var->name!==$x->expr->name) {
            $this->updateArray($x->var,$x->expr);
            return $this->value($x->expr);
        }
        if ($x instanceof E\Assign && $x->var instanceof E\ArrayDimFetch && $x->var->dim instanceof S\String_ &&
            $x->var->var instanceof E\ArrayDimFetch && ($x->var->var->dim instanceof S\String_ ||
                ($x->var->var->dim instanceof E\ArrayDimFetch && $x->var->var->dim->var instanceof E\Variable &&
                    $x->var->var->dim->dim instanceof S\String_)) &&
            $x->var->var->var instanceof E\Variable) {
            $this->updateArray($x->var,$x->expr);
            return $this->value($x->var);
        }
        if (called($x,['mock']) && !$this->namespaced && !isset($this->helpers['mock']) &&
            count($x->args)===1 && ($x->args[0]->value ?? null) instanceof E\ClassConstFetch &&
            $x->args[0]->value->name instanceof Identifier && (string)$x->args[0]->value->name==='class')
            return $this->call('\Mockery::mock',$x);
        if ($x instanceof E\ClassConstFetch && $x->class instanceof Name && (string)$x->class==='PDO' &&
            $x->name instanceof Identifier && (string)$x->name!=='class')
            return $this->invoke('\PDO::'.$x->name,[]);
        if (called($x,['array_walk_recursive']) && count($x->args)===2) {
            [$target,$fn]=argsOf($x,2);
            must($target instanceof E\Variable && is_string($target->name) && $fn instanceof E\Closure &&
                count($fn->params)<=2 && !($fn->params[1]->byRef ?? false),$x,'recursive walk inputs');
            $pair=$this->invoke('(static function($a,$visitor){$ok=\array_walk_recursive($a,$visitor);return [$ok,$a];})(...$args)',
                [$this->value($target),$this->callback($fn,outputParameters:true)]);
            $this->assignLocal($target->name,$pair.'.get(&Int(1))?');
            return $pair.'.get(&Int(0))?';
        }
        if (called($x,['array_unshift']) && count($x->args)===2 && ($target=$x->args[0]->value ?? null) instanceof E\ArrayDimFetch &&
            $target->var instanceof E\Variable && $target->dim instanceof S\String_) {
            [, $item]=argsOf($x,2);
            $pair=$this->invoke('(static function($a,$k,$v){$n=\array_unshift($a[$k],$v);return [$n,$a];})(...$args)',
                [$this->value($target->var),$this->value($target->dim),$this->value($item)]);
            $this->assignLocal($target->var->name,$pair.'.get(&Int(1))?');
            return $pair.'.get(&Int(0))?';
        }
        if (called($x,['array_pop','array_shift','array_push','array_unshift','array_splice','shuffle','data_set','data_forget'])) {
            $args = argsOf($x,in_array((string)$x->name,['array_push','array_unshift','array_splice','data_set','data_forget'],true) ? count($x->args) : 1);
            $target = array_shift($args);
            must($target instanceof E\Variable && is_string($target->name),$x,'local list target');
            $values = array_map($this->value(...),$args);
            array_unshift($values,$this->value($target));
            $pair = $this->invoke('(static function($a,...$values) { $result = \\'.$x->name.
                '($a,...$values); return [$result,$a]; })(...$args)',$values);
            $this->assignLocal($target->name,$pair.'.get(&Int(1))?');
            return $pair.'.get(&Int(0))?';
        }
        if ($x instanceof E\FuncCall && $x->name instanceof E\PropertyFetch &&
            ($key=$this->callbackKey($x->name)) && isset($this->reflectionWrappers[$key]) &&
            ($array=$x->args[2]->value ?? null) instanceof E\Array_ &&
            array_filter($array->items,static fn($item)=>$item?->byRef)) {
            [$obj,$method,$list]=argsOf($x,3);
            $object=$this->value($obj);
            $receiver=new E\Variable('subject',['rustReceiver'=>$object.'.clone()']);
            $reflection=new E\New_(new Name\FullyQualified('ReflectionMethod'),
                [new PhpParser\Node\Arg($receiver),new PhpParser\Node\Arg($method)]);
            return $this->value(new E\MethodCall($reflection,'invokeArgs',
                [new PhpParser\Node\Arg($receiver),new PhpParser\Node\Arg($list)]));
        }
        if ($x instanceof E\FuncCall && $x->name instanceof Name && count($x->args)===3 &&
            ($array=$x->args[2]->value ?? null) instanceof E\Array_ &&
            array_filter($array->items,static fn($item)=>$item?->byRef) &&
            isset($this->helpers[(string)$x->name])) {
            [$fn,$imports]=$this->helpers[(string)$x->name];
            if ($imports===null && $fn instanceof T\Function_ && count($fn->params)===3 &&
                !$fn->byRef && !$fn->attrGroups && count($fn->stmts)===3 &&
                !array_filter($fn->params,static fn($p)=>$p->byRef || $p->variadic || $p->attrGroups) &&
                ($new=$fn->stmts[0]->expr->expr ?? null) instanceof E\New_ &&
                $new->class instanceof Name && $this->name($new->class)==='\ReflectionMethod' &&
                ($scope=$new->args[0]->value ?? null) instanceof E\ClassConstFetch && $scope->class instanceof Name &&
                str_starts_with($this->name($scope->class),'\\App\\')) {
                $printer=new PhpParser\PrettyPrinter\Standard;
                $local=$fn->stmts[0]->expr->var;
                must($local instanceof E\Variable && is_string($local->name),$fn,'reflection handle');
                $ref='$'.$local->name;
                [$service,$method,$arguments]=array_map(static fn($p)=>'$'.$p->var->name,$fn->params);
                $expected=$ref.' = '.$printer->prettyPrintExpr($new).';'."\n".$ref.'->setAccessible(true);'."\n".
                    'return '.$ref.'->invokeArgs('.$service.', '.$arguments.');';
                must($printer->prettyPrint($fn->stmts)===$expected,$fn,'reflection helper');
                [$subject,$name,$list]=argsOf($x,3);
                $reflection=clone $new;
                [$classArg,$nameArg]=argsOf($new,2);
                must($nameArg instanceof E\Variable && '$'.$nameArg->name===$method,$fn,'reflection method name');
                $reflection->args[1]=new PhpParser\Node\Arg($name);
                return $this->value(new E\MethodCall($reflection,'invokeArgs',
                    [new PhpParser\Node\Arg($subject),new PhpParser\Node\Arg($list)]));
            }
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier && (string)$x->name==='invokeArgs' &&
            ($x->args[1]->value ?? null) instanceof E\Array_ &&
            array_filter($x->args[1]->value->items,static fn($item)=>$item?->byRef)) {
            [$object,$arguments] = argsOf($x,2);
            $values = [$this->value($x->var),$this->value($object)];
            $slots = $writes = [];
            foreach ($arguments->items as $index=>$item) {
                must($item && !$item->key && !$item->unpack,$x,'positional reflection argument');
                $target = $item->value;
                if ($item->byRef) {
                    must($target instanceof E\Variable && is_string($target->name) &&
                        !isset($writes[$target->name]),$x,'distinct local reflection argument');
                    $writes[$target->name] = $index;
                }
                $slots[] = ($item->byRef ? '&' : '').'$values['.$index.']';
                $values[] = $this->value($target);
            }
            $pair = $this->testingApi ? $this->invoke('invokeWith($args[0],$args[1],['.implode(',',array_map(static fn($i)=>"\$args[$i]",range(2,count($values)-1))).'])',$values) :
                $this->invoke('(static function(\\ReflectionMethod $method,$object,...$values) {'.
                ' $result = $method->invokeArgs($object,['.implode(',',$slots).']); return [$result,$values]; })(...$args)',$values);
            foreach ($writes as $name=>$index) {
                $this->assignLocal($name,$this->invoke('$args[0][1]['.$index.']',[$pair.'.clone()']));
            }
            return $pair.'.get(&Int(0))?';
        }
        if ($x instanceof E\PropertyFetch && $x->name instanceof Identifier && called($x->var,['invade'])) {
            [$obj]=argsOf($x->var,1);
            return $this->invoke('(new \ReflectionProperty($args[0],'.var_export((string)$x->name,true).'))->getValue($args[0])',
                [$this->value($obj)]);
        }
        if ($x instanceof E\PropertyFetch && $x->var->getAttribute('fakeReceiver') && $x->name instanceof Identifier)
            return $this->invoke('fakeField($args[0],'.var_export((string)$x->name,true).')',[$this->value($x->var)]);
        if ($x instanceof E\AssignOp\Coalesce && $x->var instanceof E\ArrayDimFetch && $x->var->dim &&
            $x->var->var instanceof E\Variable && is_string($name=$x->var->var->name) &&
            isset($this->references[$name],$this->variables[$name])) {
            $key = '_memo_key_'.count($this->lines);
            $index = $this->value($x->var->dim);
            $this->lines[] = "let $key = $index;";
            $existing = $this->invoke('($args[0][$args[1]] ?? null)',[$this->localValue($name),$key.'.clone()']);
            $result = '_memo_'.count($this->lines);
            $this->lines[] = "let $result = match $existing { Null => {";
            $value = $this->value($x->expr);
            $this->lines[] = "let _fresh = $value;";
            $updated = $this->invoke('(static function($a,$k,$v){$a[$k]=$v;return $a;})(...$args)',
                [$this->localValue($name),$key,'_fresh.clone()']);
            $this->assignLocal($name,$updated);
            $this->lines[] = '_fresh }, found => found };';
            return $result;
        }
        if ($x instanceof E\AssignOp\Coalesce && $x->var instanceof E\Variable &&
            is_string($x->var->name) && isset($this->variables[$x->var->name])) {
            $this->statement(new T\Expression($x));
            return $this->localValue($x->var->name);
        }
        // A PHP-backed local can be incremented in one step, including when
        // PHP must return the old value. Never detach it for a read/modify/write.
        if (($x instanceof E\PostInc || $x instanceof E\PostDec || $x instanceof E\PreInc || $x instanceof E\PreDec) &&
            $x->var instanceof E\Variable && is_string($name=$x->var->name) &&
            str_starts_with($cell=$this->variables[$name] ?? '','_promoted_')) {
            $op=$x instanceof E\PostInc || $x instanceof E\PreInc ? '++' : '--';
            $slot='$args[0]->value';
            return $this->invoke($x instanceof E\PostInc || $x instanceof E\PostDec ? $slot.$op : $op.$slot,[$cell.'.clone()']);
        }
        if (($x instanceof E\PostInc || $x instanceof E\PostDec) && $x->var instanceof E\Variable &&
            is_string($x->var->name) && isset($this->variables[$x->var->name])) {
            $previous = '_previous_'.count($this->lines);
            $this->lines[] = "let $previous = ".$this->localValue($x->var->name).';';
            $this->statement(new T\Expression($x));
            return $previous;
        }
        if (($x instanceof E\PreInc || $x instanceof E\PreDec) && $x->var instanceof E\Variable &&
            is_string($x->var->name) && isset($this->variables[$x->var->name])) {
            $this->statement(new T\Expression($x));
            return $this->localValue($x->var->name);
        }
        if ($x instanceof E\Assign && $x->var instanceof E\StaticPropertyFetch) {
            return $this->invoke('('.$this->doubleProperty($x->var).' = $args[0])',[$this->value($x->expr)]);
        }
        if ($x instanceof E\StaticPropertyFetch && $x->class instanceof E\Variable &&
            $x->name instanceof PhpParser\Node\VarLikeIdentifier)
            return $this->invoke('$args[0]::$'.$x->name,[$this->value($x->class)]);
        if ($x instanceof E\StaticPropertyFetch && $x->class instanceof Name &&
            $x->name instanceof PhpParser\Node\VarLikeIdentifier &&
            in_array((string)$x->name,['filterUsing','tagUsing','afterRecordingHook'],true) &&
            $this->name($x->class)==='\\Laravel\\Telescope\\Telescope') {
            return $this->invoke('\\Laravel\\Telescope\\Telescope::$'.$x->name,[]);
        }
        if (called($x,['call_user_func']) && count($x->args)===3 &&
            ($hook=$x->args[0]->value) instanceof E\StaticPropertyFetch && $hook->class instanceof Name &&
            $hook->name instanceof PhpParser\Node\VarLikeIdentifier && (string)$hook->name==='afterRecordingHook' &&
            $this->name($hook->class)==='\\Laravel\\Telescope\\Telescope') {
            return $this->call('\\call_user_func',$x);
        }
        if (called($x,['env']) && count($x->args)===2 && !$this->namespaced &&
            ($x->args[0]->value ?? null) instanceof S\String_ && str_ends_with($x->args[0]->value->value,"_STEPS")) {
            [$key,$default] = argsOf($x,2);
            must($key instanceof S\String_ && preg_match('/^[A-Z][A-Z0-9_]*_STEPS$/D',$key->value),
                $x,'simulation step count');
            return $this->invoke('(int) \env($args[0],$args[1])',[$this->value($key),$this->value($default)]);
        }
        if (called($x,['putenv'])) {
            [$setting] = argsOf($x,1);
            if (($setting instanceof E\BinaryOp\Concat && $setting->left instanceof S\String_ &&
                in_array($setting->left->value,['USER=','HOME=','QUEUE_FAILED_DRIVER=',...projectNames('environment')],true)) || $setting instanceof S\InterpolatedString || $setting instanceof E\Variable || $setting instanceof E\Ternary) {
                return $this->invoke('FixtureEnvironment::put($args[0])',[$this->value($setting)]);
            }
            must($setting instanceof S\String_ && preg_match('/^[A-Za-z][A-Za-z0-9_]*(?:=.*)?$/D',$setting->value) &&
                !str_contains($setting->value,"\0"),$x,'literal test environment setting');
            return $this->invoke('setTestEnvironment('.var_export($setting->value,true).')',[]);
        }
        if ($x instanceof E\Include_ && $x->type===E\Include_::TYPE_REQUIRE && called($x->expr,['resource_path'])) {
            [$path] = argsOf($x->expr,1);
            must($path instanceof S\InterpolatedString && count($path->parts)===3 &&
                $path->parts[0] instanceof PhpParser\Node\InterpolatedStringPart &&
                $path->parts[2] instanceof PhpParser\Node\InterpolatedStringPart &&
                $path->parts[2]->value==='.defaults.php',$path,'resource defaults path');
            return $this->invoke('literalResourceDefaults($args[0])',[$this->value($path)]);
        }
        if ($x instanceof E\Include_ && $x->type===E\Include_::TYPE_REQUIRE && called($x->expr,['config_path'])) {
            [$path] = argsOf($x->expr,1);
            must($path instanceof S\String_ && preg_match('/^[a-zA-Z0-9_-]+[.]php$/D',$path->value),
                $x,'literal configuration filename');
            return $this->invoke('(static fn() => require \\config_path('.var_export($path->value,true).'))()',[]);
        }
        if ($x instanceof E\Include_ && $x->type===E\Include_::TYPE_REQUIRE && $this->staticAssertions &&
            $x->expr instanceof E\BinaryOp\Concat && $x->expr->left instanceof S\String_ &&
            str_ends_with($x->expr->left->value,'/tests/Arch') && $x->expr->right instanceof S\String_ &&
            preg_match('~^/[.][.]/Support/Arch/Baselines/([A-Za-z0-9_]+[.]php)$~D',$x->expr->right->value,$match)) {
            return $this->invoke('literalBaseline(\\base_path($args[0]))',[
                $this->value(new S\String_('tests/Support/Arch/Baselines/'.$match[1]))]);
        }
        if ($x instanceof E\Include_ && $x->type===E\Include_::TYPE_REQUIRE && $this->staticAssertions &&
            (($x->expr instanceof E\Variable && $x->expr->name==='baselinePath') ||
                (called($x->expr,['base_path']) && count($x->expr->args)===1 &&
                    ($x->expr->args[0]->value ?? null) instanceof S\String_ &&
                    str_starts_with($x->expr->args[0]->value->value,'tests/Support/Arch/Baselines/')))) {
            return $this->invoke('literalBaseline($args[0])',[$this->value($x->expr)]);
        }
        if ($x instanceof E\Clone_) return $this->invoke('(clone $args[0])',[$this->value($x->expr)]);
        if ($x instanceof E\Isset_ && count($x->vars)>1) {
            $checks = [];
            foreach ($x->vars as $target) {
                $part = $this->block(new E\Isset_([$target]));
                $checks[] = '('.$part.').truthy()';
            }
            return 'Bool('.implode(' && ',$checks).')';
        }
        if ($x instanceof E\Empty_ || ($x instanceof E\Isset_ && count($x->vars)===1)) {
            $empty = $x instanceof E\Empty_;
            $target = $empty ? $x->expr : $x->vars[0];
            $access = '';
            $keys = [];
            while ($target instanceof E\ArrayDimFetch || $target instanceof E\PropertyFetch) {
                if ($target instanceof E\ArrayDimFetch) {
                    $index = $target->dim;
                    if ($index instanceof E\Cast\Int_) $index = $index->expr;
                    must($this->simpleKey($index) || $index instanceof E\Variable || $index instanceof E\BinaryOp\Concat ||
                        ($index instanceof E\PropertyFetch && ($index->var instanceof E\Variable || $index->var instanceof E\PropertyFetch) &&
                            $index->name instanceof Identifier && in_array((string)$index->name,['value','name','alias','id'],true)) ||
                        ($index instanceof E\BinaryOp\Plus && $index->left instanceof E\Variable &&
                            $index->right instanceof S\Int_) ||
                        ($index instanceof E\ClassConstFetch && $index->class instanceof Name &&
                            $index->name instanceof Identifier) ||
                        ($index instanceof E\ArrayDimFetch && $index->var instanceof E\Variable &&
                            $this->simpleKey($index->dim)), $target,'isset index');
                    $keys[] = $target->dim;
                    $access = '[$args['.count($keys).']]'.$access;
                } else {
                    must($target->name instanceof Identifier,$target,'isset member');
                    $access = '->'.$target->name.$access;
                }
                $target = $target->var;
            }
            $base=$target instanceof E\Variable && is_string($target->name) && $target->name!=='this' &&
                $target->name!=='GLOBALS' && !str_starts_with($target->name,'_') && !isset($this->variables[$target->name]) ?
                'Null' : $this->value($target);
            if ($access==='') return $empty ? 'Bool(!('.$base.').truthy())' : 'Bool('.$base.' != Null)';
            $args = [$base];
            foreach (array_reverse($keys,true) as $i=>$key) $args[$i+1] = $this->value($key);
            ksort($args);
            return $this->invoke(($empty?'empty':'isset').'($args[0]'.$access.')',$args,$x->getAttribute('rowIndex'));
        }
        // The settings of the application, wherever the path starts.
        if ($x instanceof E\Include_ && in_array($x->type,[E\Include_::TYPE_REQUIRE,E\Include_::TYPE_INCLUDE],true) &&
            called($x->expr,['base_path']) && ($path=$x->expr->args[0]->value ?? null) instanceof S\String_ &&
            preg_match('~^config/[a-zA-Z0-9_-]+[.]php$~D',$path->value))
            return $this->invoke('(static fn() => require \base_path('.var_export($path->value,true).'))()',[]);
        if ($x instanceof E\Include_ && in_array($x->type,[E\Include_::TYPE_REQUIRE,E\Include_::TYPE_INCLUDE],true) &&
            called($x->expr,['database_path','base_path'])) {
            [$path] = argsOf($x->expr,1);
            if ($path instanceof E\ConstFetch) $path=$this->constants[(string)$path->name] ?? $path;
            $base=called($x->expr,['base_path']);
            if ($base) {
                $start=$path instanceof E\BinaryOp\Concat ? $path->left : $path;
                must($start instanceof S\String_ && str_starts_with($start->value,'database/'),$x,'literal database path');
                $start=new S\String_(substr($start->value,9));
                $path=$path instanceof E\BinaryOp\Concat ? new E\BinaryOp\Concat($start,$path->right) : $start;
            }
            if (($path instanceof S\String_ && preg_match('~^migrations/(?:tenant/|central/)?[0-9]{4}_[a-zA-Z0-9_]+[.]php$~D',$path->value)) ||
                ($path instanceof S\InterpolatedString && count($path->parts)===2 &&
                ($path->parts[0]->value ?? null)==='migrations/' && $path->parts[1] instanceof E\Variable) ||
                ($path instanceof E\BinaryOp\Concat && $path->left instanceof S\String_ &&
                    $path->left->value==='migrations/' && $path->right instanceof E\Variable)) {
                $this->privateTemp = true;
                return $this->invoke('loadMigration($args[0],'.($base?'true':'false').')',[$this->value($path)]);
            }
            must(($path instanceof S\String_ && preg_match('~^operations/[a-zA-Z0-9_-]+[.]php$~D',$path->value)) ||
                ($path instanceof S\InterpolatedString &&
                    (count($path->parts)===2 || (count($path->parts)===3 && ($path->parts[2]->value ?? null)==='.php')) &&
                    ($path->parts[0]->value ?? null)==='operations/' && $path->parts[1] instanceof E\Variable) ||
                ($path instanceof E\BinaryOp\Concat && $path->left instanceof S\String_ &&
                    $path->left->value==='operations/' && $path->right instanceof E\Variable),
                $x,'literal database operation');
            $this->privateTemp=true;
            return $this->invoke('loadOperation($args[0],'.($base?'true':'false').')',[$this->value($path)]);
        }
        if ($x instanceof E\Match_) return $this->selection($x);
        if ($this->testingApi && ($case=$this->enumScalar($x))!==null) return $case;
        if ($x instanceof E\PropertyFetch && $x->name instanceof Identifier && (string)$x->name==='value' &&
            $x->var instanceof E\MethodCall && $x->var->name instanceof Identifier &&
            in_array((string)$x->var->name,['toBeInstanceOf','toBeString','toBeInt','toBeArray'],true) && called($x->var->var,['expect'])) {
            // Keep the asserted object, evaluating the subject exactly once.
            [$subject] = argsOf($x->var->var,1);
            $expr = $this->value($subject);
            $local = '_asserted_'.count($this->lines);
            $this->lines[] = "let $local = $expr;";
            $check = clone $x->var;
            $check->var = clone $check->var;
            $receiver = new E\Variable('receiver',['rustReceiver'=>$local.'.clone()']);
            $check->var->args = [new PhpParser\Node\Arg($receiver)];
            $this->statement(new T\Expression($check));
            return $local;
        }
        if ($x instanceof E\Closure || $x instanceof E\ArrowFunction) {
            $prior=$this->inTemporaryWriter;
            $this->inTemporaryWriter=$x instanceof E\Closure && count($x->params)>=2 &&
                $x->params[1]->type instanceof Identifier && (string)$x->params[1]->type==='string' &&
                ($first=$x->stmts[0]->expr ?? null) instanceof E\Assign && $first->expr instanceof E\BinaryOp\Concat &&
                $first->expr->left instanceof E\Variable && $first->expr->left->name===$x->params[1]->var->name &&
                $first->expr->right instanceof S\String_ && preg_match('~^/[\w-]+[.][a-z]+$~D',$first->expr->right->value);
            if ($x instanceof E\Closure && count($x->params)===1 && $x->params[0]->type instanceof Name &&
                $this->name($x->params[0]->type,true)==='\Illuminate\Process\PendingProcess')
                $this->inTemporaryWriter=true;
            try { return $this->callback($x,(bool)$x->getAttribute('discardExpectation'),(bool)$x->getAttribute('outputParameters')); }
            finally { $this->inTemporaryWriter=$prior; }
        }
        if ($x instanceof E\Throw_ && $x->expr instanceof E\New_ && $x->expr->class instanceof Name) {
            $class = $this->name($x->expr->class);
            return $this->call('throw new '.$class,$x->expr);
        }
        if ($x instanceof E\Throw_) return $this->invoke('(throw $args[0])',[$this->value($x->expr)]);
        if ($x instanceof E\BooleanNot) return 'Bool(!('.$this->value($x->expr).').truthy())';
        if ($x instanceof E\BinaryOp\LogicalXor) {
            $left = $this->value($x->left);
            $right = $this->value($x->right);
            return 'Bool(('.$left.').truthy() ^ ('.$right.').truthy())';
        }
        if ($x instanceof E\BinaryOp\BooleanAnd || $x instanceof E\BinaryOp\BooleanOr) {
            $left = $this->value($x->left);
            $op = $x instanceof E\BinaryOp\BooleanAnd ? ' && ' : ' || ';
            $temp = '_boolean_'.count($this->lines);
            $before = $this->variables;
            if ($x instanceof E\BinaryOp\BooleanAnd) $this->assumeTrue($x->left);
            $assumed = array_diff_key($this->variables,$before);
            $right = $this->onSomePaths($x->right,fn()=>$this->block($x->right));
            $this->variables = array_diff_key($this->variables,$assumed);
            $this->lines[] = 'let '.$temp.' = Bool(('.$left.').truthy()'.$op.'('.$right.').truthy());';
            return $temp;
        }
        if ($x instanceof E\Ternary) return $this->ternaryValue($x);
        if (($x instanceof E\Variable && $x->name === 'this') || (called($x,['test']) && !$x->args)) {
            $this->context = true;
            return $this->invoke('context()',[]);
        }
        if ($x instanceof E\New_ && $x->class instanceof T\Class_) return $this->anonymousConstructor($x);
        $schemaModel = $x instanceof E\New_ && !$x->args ? $x->class : $x;
        if ($schemaModel instanceof E\StaticPropertyFetch && $schemaModel->class instanceof E\Variable &&
            $schemaModel->name instanceof PhpParser\Node\VarLikeIdentifier && (string)$schemaModel->name==='model') {
            $model = $this->invoke('modelClass(schemaClass($args[0])::$model)',[$this->value($schemaModel->class)]);
            return $x instanceof E\New_ ? $this->invoke('new $args[0]()',[$model]) : $model;
        }
        if ($x instanceof E\MethodCall && $x->var instanceof E\New_ &&
            $x->var->class instanceof E\Variable && !$x->var->args && $x->name instanceof Identifier &&
            in_array((string)$x->name,['getTable','relationResolver'],true)) {
            argsOf($x,(string)$x->name==='getTable' ? 0 : 2);
            $model = $this->invoke('modelClass($args[0])',[$this->value($x->var->class)]);
            $object = $this->invoke('new $args[0]()',[$model]);
            return $this->call('$args[0]->'.$x->name,$x,[$object]);
        }
        if ($x instanceof E\New_ && $x->class instanceof E\Variable) return $this->variableConstructor($x);
        if ($x instanceof E\New_ && $x->class instanceof Name) {
            $this->keepsArguments($x->class,'__construct',$x->args,$x);
            return $this->call('new '.$this->name($x->class),$x);
        }
        if ($x instanceof E\Variable && $x->hasAttribute('rustReceiver')) return $x->getAttribute('rustReceiver');
        if ($x instanceof E\Instanceof_ && $x->class instanceof E\Variable) {
            return $this->invoke('(static fn($object, $class) => $object instanceof $class)(...$args)',
                [$this->value($x->expr),$this->value($x->class)]);
        }
        if ($x instanceof E\Instanceof_ && $x->class instanceof Name) {
            return $this->invoke('($args[0] instanceof '.$this->name($x->class,true).')',[$this->value($x->expr)]);
        }
        if (($result = $this->nullableChain($x)) !== null) return $result;
        if ($x instanceof E\MethodCall || $x instanceof E\PropertyFetch) {
            if ($x instanceof E\PropertyFetch && ($x->name instanceof E\Variable || $x->name instanceof E\ClassConstFetch ||
                ($x->name instanceof S\String_ && preg_match('/^[a-zA-Z][ a-zA-Z0-9_]*$/D',$x->name->value)) ||
                ($x->name instanceof E\MethodCall && $x->name->name instanceof Identifier &&
                    (string)$x->name->name==='column' && !$x->name->args && $x->name->var instanceof E\ClassConstFetch))) {
                return $this->invoke('$args[0]->{$args[1]}',[$this->value($x->var),$this->value($x->name)]);
            }
            if ($x instanceof E\MethodCall && !$x->name instanceof Identifier) {
                if ($x->name instanceof E\Variable && is_string($x->name->name)) {
                    $variable = $x->name->name;
                    $slot = $this->variables[$variable] ?? '';
                    $method = $this->literalMethods[$slot] ?? null;
                    if ($method && preg_match('/^[a-zA-Z][a-zA-Z0-9_]*$/D',$method) &&
                        !preg_match('/^(assert|expect|mock|should|test|fail)/i',$method)) {
                        return $this->call('$args[0]->'.$method,$x,[$this->value($x->var)]);
                    }
                }
                if (($x->name instanceof E\Variable || called($x->name,['strtolower'])) &&
                    $x->var instanceof E\MethodCall && $x->var->name instanceof Identifier &&
                    in_array((string)$x->var->name,['withData','expects','jsonApi','withHeader'],true)) {
                    return $this->call('$args[0]->{match (strtolower($args[1])) { "get","post","put","patch","delete" => $args[1], default => throw new \\PestRustUnit\\Stopped("Unknown request method") }}',
                        $x,[$this->value($x->var),$this->value($x->name)]);
                }
                $context = ($x->var instanceof E\Variable && $x->var->name==='this') ||
                    (called($x->var,['test']) && !$x->var->args);
                $jsonHelper = ($context || $x->var instanceof E\Variable) && $x->name instanceof E\BinaryOp\Concat &&
                    $x->name->right instanceof S\String_ && $x->name->right->value==='Json';
                if ($jsonHelper || ($context && $x->name instanceof E\Variable)) {
                    $target = '$args[0]->{match (strtolower($args[1])) { "getjson","postjson","putjson","patchjson","deletejson" => $args[1], default => throw new \\PestRustUnit\\Stopped("Unknown JSON operation") }}';
                    return $this->call($target,$x,[$this->value($x->var),$this->value($x->name)]);
                }
                if (!$context && $x->var instanceof E\Variable && $x->name instanceof E\Variable &&
                    !$x->isFirstClassCallable() && count($x->args)<=1) {
                    $values = [$this->value($x->var),$this->value($x->name)];
                    if (!$x->args) return $this->invoke('enumCaseMethod($args[0],$args[1])',$values);
                    [$arg] = argsOf($x,1);
                    $values[] = $this->value($arg);
                    return $this->invoke('payloadOption(...$args)',$values);
                }
                if (!$context && !$x->args && ($x->name instanceof E\Variable || $x->name instanceof E\Ternary) &&
                    ($x->var instanceof E\MethodCall || $x->var instanceof E\StaticCall)) {
                    $base = $x->var;
                    while ($base instanceof E\MethodCall) $base = $base->var;
                    must($base instanceof E\StaticCall && $base->name instanceof Identifier &&
                        in_array((string)$base->name,['factory','new'],true),$x,'dynamic member');
                    return $this->invoke('factoryState($args[0],$args[1])',[$this->value($x->var),$this->value($x->name)]);
                }
            }
            must($x->name instanceof Identifier,$x,'dynamic member');
            if ($this->testingApi && $x instanceof E\MethodCall && ($native=$this->nativeRequest($x) ?? $this->nativeJsonApi($x))!==null) return $native;
            $member = (string)$x->name;
            if ($x instanceof E\MethodCall && isset($this->activeTraitMethods[$member]) &&
                $x->var instanceof E\Variable && $x->var->name==='this') {
                return $this->traitCall($x,$member);
            }
            if ($member==='each' && $x instanceof E\MethodCall && count($x->args)===1 &&
                ($x->args[0]->value ?? null) instanceof E\ArrowFunction) {
                $fn = $x->args[0]->value;
                $root = $fn->expr;
                while ($root instanceof E\MethodCall || $root instanceof E\PropertyFetch) $root = $root->var;
                if ($fn->returnType instanceof Name && $this->name($fn->returnType,true)==='\\Pest\\Expectation' &&
                    $fn->expr instanceof E\MethodCall && called($fn->expr->var,['expect']) &&
                    $fn->expr->name instanceof Identifier && str_starts_with((string)$fn->expr->name,'to')) {
                    $fn = clone $fn;
                    $fn->returnType = null;
                }
                if (called($root,['expect']) && !$fn->returnType) {
                    argsOf($x,1);
                    $collection = $this->value($x->var);
                    $callback = $this->callback($fn,ignoreExpectationResult:true);
                    // Laravel stops only for a strict false. A successful
                    // expectation and the translated void callback both continue.
                    return $this->invoke('eachCollection($args[0],$args[1])',[$collection,$callback]);
                }
            }
            if ($member==='run' && $x instanceof E\MethodCall && !$x->args) {
                // commandCheck already executes the pending command to read its exit code.
                $exitCode = $this->commandCheck($x->var,true);
                if ($exitCode !== null) return $exitCode;
            }
            if ($x instanceof E\MethodCall && in_array($member,projectNames('temporary_file_methods'),true)) {
                $this->privateTemp = $this->hasTemporaryFile = true;
            }
            if ($x instanceof E\MethodCall && !in_array($member,projectNames('relation_methods'),true) && str_starts_with($member,'assert')) {
                return $this->commandCheck($x) ?? $this->responseChecks($x);
            }
            if ($member==='expects' && $x instanceof E\MethodCall && $x->var instanceof E\MethodCall &&
                $x->var->name instanceof Identifier && (string)$x->var->name==='jsonApi') {
                [$resource] = argsOf($x,1);
                return $this->invoke('jsonApiType($args[0],$args[1])',[$this->value($x->var),$this->value($resource)]);
            }
            if ($x instanceof E\MethodCall && in_array($member,['shouldHaveReceived','shouldNotHaveReceived'],true)) {
                return $this->spyCheck($x,$this->value($x->var));
            }
            if ($x instanceof E\MethodCall && in_array($member,['shouldReceive','shouldNotReceive','expects','shouldIgnoreMissing','shouldAllowMockingProtectedMethods'],true)) {
                $guard = $member==='expects' ? 'expectsTarget' : 'mockTarget';
                return $this->call($guard.'($args[0])->'.$member,$x,[$this->value($x->var)]);
            }
            if ($x instanceof E\MethodCall && $member==='andReturnUsing' && count($x->args)===1 &&
                ($fn=$x->args[0]->value ?? null) instanceof E\Closure &&
                array_filter($fn->params,static fn($p)=>$p->byRef)) {
                argsOf($x,1);
                return $this->invoke('$args[0]->andReturnUsing($args[1])',
                    [$this->value($x->var),$this->callback($fn,outputParameters:true)]);
            }
            if ($x instanceof E\MethodCall && in_array($member,['mock','partialMock','spy','mockArtisan'],true) &&
                (($x->var instanceof E\Variable && $x->var->name==='this') || (called($x->var,['test']) && !$x->var->args))) {
                return $this->call('$args[0]->'.$member,$x,[$this->value($x->var)]);
            }
            if ($x instanceof E\MethodCall && $member==='zipArchiveExtractEntry') {
                // A service may create files using PHP's process-wide sys_get_temp_dir().
                $this->privateTemp = true;
            }
            if ($x instanceof E\MethodCall && $member==='shouldRetry' && !$x->args) {
                return $this->invoke('($args[0] instanceof \\UnitEnum ? enumPredicate($args[0],"shouldRetry") : applicationPredicate($args[0],"shouldRetry")())',[$this->value($x->var)]);
            }
            if ($x instanceof E\MethodCall && isset($this->fakeActions[$member]) &&
                count($this->fakeActions[$member])===1) {
                $class = array_key_first($this->fakeActions[$member]);
                $hash = $this->sourceHashes[$class] = $this->fakeActions[$member][$class];
                $target = $this->invoke('verifiedFake($args[0],'.var_export($class,true).','.var_export($hash,true).')',[$this->value($x->var)]);
                return $this->call('$args[0]->'.$member,$x,[$target]);
            }
            if ($member==='shouldReport' && $x instanceof E\MethodCall) {
                [$error] = argsOf($x,1);
                return $this->invoke('(static fn(\\Illuminate\\Contracts\\Debug\\ExceptionHandler $handler, \\Throwable $error) => $handler->shouldReport($error))(...$args)',
                    [$this->value($x->var),$this->value($error)]);
            }
            if ($member==='expectations' && $x instanceof E\MethodCall && !$x->args) {
                return $this->invoke('(static fn(\\Illuminate\\Database\\Eloquent\\Model $model): \\Illuminate\\Database\\Eloquent\\Relations\\Relation => $model->expectations())($args[0])',
                    [$this->value($x->var)]);
            }
            if ($member==='__toArray' && $x instanceof E\MethodCall && !$x->args) {
                return $this->invoke('(static fn(\\mikehaertl\\pdftk\\DataFields $fields)=>$fields->__toArray())($args[0])',
                    [$this->value($x->var)]);
            }
            if ($x instanceof E\MethodCall && $member==='shouldUse' && called($x->var,['auth']) && !$x->var->args) {
                return $this->call('$args[0]->shouldUse',$x,[$this->value($x->var)]);
            }
            if ($x instanceof E\MethodCall && preg_match('/^should[A-Z]/D',$member) &&
                !preg_match('/^should(?:Not)?(?:Receive|HaveReceived|AllowMocking|IgnoreMissing|DeferMissing)$/D',$member) &&
                $member!=='shouldSend' && !$x->isFirstClassCallable()) {
                if ($this->testingApi) return $this->call('$args[0]->'.$member,$x,[$this->value($x->var)]);
                return $this->call('applicationPredicate($args[0],'.var_export($member,true).')',$x,[$this->value($x->var)]);
            }
            if ($x instanceof E\MethodCall && $member==='__invoke' && $x->var instanceof E\MethodCall &&
                $x->var->name instanceof Identifier && (string)$x->var->name==='setContainer' && !$x->args)
                return $this->invoke('(static fn(\Illuminate\Database\Seeder $seeder)=>$seeder())($args[0])',[$this->value($x->var)]);
            if ($x instanceof E\MethodCall && isset(projectNames('guard_methods')[$member])) {
                $type=projectNames('guard_methods')[$member];
                must(in_array($type,['string','?float'],true),$x,'expected string or ?float for '.$member);
                return $this->call('applicationGuard($args[0],'.var_export($member,true).','.var_export($type,true).')',$x,[$this->value($x->var)]);
            }
            if ($x instanceof E\MethodCall && in_array($member,projectNames('relation_methods'),true) && !$x->args)
                return $this->invoke('(static fn(\Illuminate\Database\Eloquent\Model $model): \Illuminate\Database\Eloquent\Relations\Relation=>$model->'.$member.'())($args[0])',[$this->value($x->var)]);
            if ($x instanceof E\MethodCall && isset($this->forwardOutputs[$member])) {
                $values=[$this->value($x->var)];
                $slots=[];
                foreach (argsOf($x,count($x->args)) as $i=>$arg) {
                    $values[]=$this->value($arg);
                    $slots[]='$args['.($i+1).']';
                    if (isset($this->forwardOutputs[$member][$i])) {
                        must($arg instanceof E\Variable && is_string($arg->name),$arg,'forward output variable');
                        $writes[$i]=$arg->name;
                    }
                }
                $pair=$this->testingApi ? $this->invoke('callWith($args[0],'.var_export($member,true).',['.implode(',',$slots).'])',$values) : $this->invoke('(static function($args){$out=$args[0]->'.$member.'('.implode(',',$slots).');return [$out,$args];})($args)',$values);
                foreach ($writes ?? [] as $i=>$name)
                    $this->assignLocal($name,$this->invoke('$args[0][1]['.($i+($this->testingApi ? 0 : 1)).']',[$pair.'.clone()']));
                return $pair.'.get(&Int(0))?';
            }
            if ($x instanceof E\MethodCall && $member==='fail' && $x->args && !($x->var instanceof E\Variable && $x->var->name==='this'))
                return $this->call('applicationGuard($args[0],"fail")',$x,[$this->value($x->var)]);
            // What a callback of the application calls to fail the test.
            if ($x instanceof E\MethodCall && $member==='fail' && $x->var instanceof E\Variable && $x->var->name==='this' && count($x->args)<=1)
                return $this->invoke('testFailure('.($x->args ? '$args[0]' : '""').')',$x->args ? [$this->value(argsOf($x,1)[0])] : []);
            // $service->expectedTotal() is of the application: what checks is expect(), expects() or expectException().
            must($x instanceof E\PropertyFetch || in_array($member,['shouldSend','__serialize','__unserialize'],true) ||
                !preg_match('/^(?:(?:assert|expects?|mock|should|markTest)(?![a-z])|(?i:fail$|__|toHave|toBe|toContain|toMatch))/',$member),$x,'test operation: '.$member);
            if ($this->browserPage && $x instanceof E\MethodCall && $x->var instanceof E\Variable &&
                $x->var->name==='this' && !$x->isFirstClassCallable()) {
                return $this->pageHelper($x);
            }
            $object = $this->value($x->var);
            if ($x instanceof E\MethodCall && $x->var->getAttribute('fakeReceiver')) {
                must(!$x->isFirstClassCallable(),$x,'fake callable');
                return $this->call('fakeMethod($args[0],'.var_export($member,true).')',$x,[$object]);
            }
            if ($x instanceof E\MethodCall && $x->isFirstClassCallable()) {
                $owner=$this->fixtureReceivers[$this->callbackKey($x->var) ?? ''] ?? $this->factoryOwner($x->var);
                if (!$x->getAttribute('containerCalls') && (!$owner || str_starts_with($owner,'App\\')))
                    must(!isset($this->referenceMethods()[strtolower($member)]),$x,'method callable with possible reference parameters');
                return $this->invoke('$args[0]->'.$member.'(...)',[$object]);
            }
            if ($x instanceof E\PropertyFetch) return $this->invoke('$args[0]->'.$member,[$object]);
            // app()->call($job->handle(...)): the container finds the arguments, so the method has no variable of the test to write.
            if ($member==='call' && called($x->var,['app']) && !$x->var->args && ($x->args[0]->value ?? null) instanceof E\MethodCall)
                $x->args[0]->value->setAttribute('containerCalls',true);
            return $this->call('$args[0]->'.$member,$x,[$object]);
        }
        if ($x instanceof E\StaticPropertyFetch && $x->class instanceof Name &&
            $x->name instanceof PhpParser\Node\VarLikeIdentifier) {
            $symbol = $this->name($x->class).'::$'.$x->name;
            if (in_array($symbol,['\\Illuminate\\Database\\Schema\\Builder::$defaultStringLength',
                '\\Laravel\\Telescope\\Telescope::$hiddenRequestHeaders',
                '\\Laravel\\Telescope\\Telescope::$hiddenRequestParameters'],true)) return $this->invoke($symbol,[]);
            return $this->invoke($this->doubleProperty($x),[]);
        }
        if ($x instanceof E\StaticCall && $x->class instanceof Name && $x->name instanceof Identifier &&
            (string)$x->name==='bind' && $this->name($x->class,true)==='\\Closure') {
            return $this->boundAccess($x);
        }
        if ($x instanceof E\FuncCall && $x->name instanceof E\New_ && $x->name->class instanceof Name &&
            str_starts_with($this->name($x->name->class),'\\App\\')) {
            return $this->call('($args[0])',$x,[$this->value($x->name)]);
        }
        if ($x instanceof E\FuncCall && $x->name instanceof E\StaticCall && $x->name->class instanceof Name &&
            $this->name($x->name->class,true)==='\\Closure' && $x->name->name instanceof Identifier &&
            (string)$x->name->name==='bind' && !$x->args) {
            [$reader,$object,$scope] = argsOf($x->name,3);
            if ($reader instanceof E\ArrowFunction && !$reader->params && !$reader->static &&
                !$reader->byRef && !$reader->attrGroups && !$reader->returnType &&
                ($method=$reader->expr) instanceof E\MethodCall && $method->var instanceof E\Variable &&
                $method->var->name==='this' && $method->name instanceof E\Variable && count($method->args)===1 &&
                $method->args[0] instanceof PhpParser\Node\Arg && $method->args[0]->unpack &&
                $method->args[0]->value instanceof E\Variable && $scope instanceof E\ClassConstFetch &&
                $scope->class instanceof Name && $scope->name instanceof Identifier && (string)$scope->name==='class' &&
                str_starts_with($class=$this->name($scope->class),'\\App\\')) {
                return $this->invoke('boundApplicationCall('.$class.'::class,...$args)',
                    [$this->value($object),$this->value($method->name),$this->value($method->args[0]->value)]);
            }
            if ($reader instanceof E\Closure || ($reader instanceof E\ArrowFunction && $reader->expr instanceof E\MethodCall))
                return $this->boundService($reader,$object,$scope,true);
            must($reader instanceof E\ArrowFunction && !$reader->params && !$reader->static &&
                !$reader->byRef && !$reader->attrGroups && $reader->expr instanceof E\PropertyFetch &&
                $reader->expr->var instanceof E\Variable && $reader->expr->var->name==='this' &&
                $reader->expr->name instanceof Identifier && $scope instanceof E\ClassConstFetch &&
                $scope->class instanceof Name && $scope->name instanceof Identifier && (string)$scope->name==='class',
                $x,'bound property reader');
            $class = $this->name($scope->class);
            $smtpThreshold = $class==='\\Symfony\\Component\\Mailer\\Transport\\Smtp\\SmtpTransport' &&
                (string)$reader->expr->name==='pingThreshold';
            must($smtpThreshold || str_starts_with($class,'\\App\\'),$x,'application scope required');
            $type = $reader->returnType ? ': '.$this->typeSignature($reader->returnType) : '';
            return $this->invoke('\\Closure::bind(fn()'.$type.' => $this->'.$reader->expr->name.
                ',$args[0],'.$class.'::class)()',[$this->value($object)]);
        }
        if ($x instanceof E\FuncCall && $x->name instanceof E\StaticCall && $x->name->class instanceof Name &&
            $this->name($x->name->class,true)==='\Closure' && $x->name->name instanceof Identifier &&
            (string)$x->name->name==='bind' && ($reader=$x->name->args[0]->value ?? null) instanceof E\Closure &&
            !$reader->uses && ($outputs=array_filter($reader->params,static fn($p)=>$p->byRef))) {
            $reader->setAttribute('outputParameters',true);
            return $this->outputCall($x,$outputs);
        }
        if ($x instanceof E\FuncCall && ($x->name instanceof E\Closure || $x->name instanceof E\ArrowFunction) &&
            ($outputs=array_filter($x->name->params,static fn($param)=>$param->byRef))) {
            $x->name->setAttribute('outputParameters',true);
            return $this->outputCall($x,$outputs);
        }
        if ($x instanceof E\FuncCall && ($x->name instanceof E\StaticCall || $x->name instanceof E\MethodCall ||
            $x->name instanceof E\FuncCall || $x->name instanceof E\ArrowFunction || $x->name instanceof E\Closure)) {
            return $this->call('asClosure($args[0])',$x,[$this->value($x->name)]);
        }
        if ($x instanceof E\FuncCall && ($fn=$x->getAttribute('pageClosure'))) {
            return $this->helper($x,'@pageClosure:'.$fn->getStartFilePos());
        }
        if ($x instanceof E\FuncCall && $x->name instanceof E &&
            ($key=$this->callbackKey($x->name))!==null && ($outputs=$this->callbackOutputs[$key] ?? null)) {
            if (!$outputs instanceof Identifier) return $this->outputCall($x,$outputs);
            $method=new E\MethodCall($x->name,$outputs,$x->args);
            return $this->outputArguments($x,$this->outputPositions($method),[$this->value($x->name)],'asClosure($args[0])',false);
        }
        // A data set can have the name of a function of the test file, which PHP does not declare here.
        must(!$this->testingApi || !$x instanceof E\FuncCall || !$x->name instanceof E\Variable || $this->parameterType($x->name)!=='string',$x,'function named by a text');
        if ($x instanceof E\FuncCall && ($x->name instanceof E\Variable || $x->name instanceof E\PropertyFetch || $x->name instanceof E\NullsafePropertyFetch || $x->name instanceof E\StaticPropertyFetch || $x->name instanceof E\ArrayDimFetch)) {
            return $this->call('asClosure($args[0])',$x,[$this->value($x->name)]);
        }
        if ($x instanceof E\FuncCall && $x->name instanceof Name && $x->name->isUnqualified() &&
            isset($this->helpers[(string)$x->name])) {
            $name = (string)$x->name;
            // Callers that only want some slots of a result keep the Rust version.
            if (!$x->getAttribute('discardRows') && !$x->getAttribute('discardSlots') && !$x->isFirstClassCallable() &&
                !array_filter($this->helpers[$name][0]->params,static fn($p)=>$p->byRef) &&
                ($native=$this->nativeHelper($name))!==null) {
                // fn ($n) => expect($n)->toBe(4), given to a helper that reads nothing of what its callback returns.
                foreach ($x->args as $i=>$arg) if (!$arg->name && !$arg->unpack && $arg->value instanceof E\ArrowFunction && !$arg->value->returnType &&
                    isset($this->helpers[$name][0]->params[$i]) && $this->discardedCallback($this->helpers[$name][0],$this->helpers[$name][0]->params[$i]->var->name))
                    $arg->value->setAttribute('discardExpectation',true);
                return $this->call('\\PestRustUnit\\'.$native,$x);
            }
            return $x->isFirstClassCallable() ? $this->helperClosure($x,$name) : $this->helper($x,$name);
        }
        if (called($x,['end','reset'])) {
            [$array] = argsOf($x,1);
            if ($array instanceof E\StaticPropertyFetch && $array->class instanceof Name &&
                $this->name($array->class)==='\Laravel\Telescope\Telescope' &&
                $array->name instanceof PhpParser\Node\VarLikeIdentifier && (string)$array->name==='tagUsing')
                return $this->invoke('\\'.$x->name.'(\Laravel\Telescope\Telescope::$tagUsing)',[]);
            must($array instanceof E\Variable || $array instanceof E\ArrayDimFetch ||
                ($array instanceof E\PropertyFetch && $array->name instanceof Identifier),$x,'array pointer target');
            return $this->invoke('\\'.$x->name.'($args[0])',[$this->value($array)]);
        }
        if (called($x,['compact'])) {
            $entries = [];
            foreach (argsOf($x,count($x->args)) as $arg) {
                $name = lit($arg);
                must(isset($this->variables[$name]),$arg,'unknown compact variable');
                $entries[$name] = '(text('.quoteRs($name).'),'.$this->localValue($name).')';
            }
            return 'Array(vec!['.implode(',',$entries).'])';
        }
        if (called($x,['libxml_set_external_entity_loader'])) {
            [$loader] = argsOf($x,1);
            must($loader instanceof E\ConstFetch && strtolower((string)$loader->name)==='null',$x,'expected loader reset');
            return $this->invoke('\\libxml_set_external_entity_loader(null)',[]);
        }
        if (called($x,['sodium_crypto_sign_keypair','sodium_crypto_sign_publickey','sodium_crypto_sign_secretkey',
            'sodium_crypto_sign_detached','openssl_pkcs12_read','openssl_pkey_new','openssl_pkey_get_private','openssl_pkey_get_details','openssl_csr_new','openssl_csr_sign',
            'openssl_pkey_export','openssl_x509_export','openssl_pkcs12_export','openssl_sign','openssl_verify','openssl_x509_parse'])) {
            return $this->fixtureCertificate($x);
        }
        if (called($x,['ob_start','ob_get_clean'])) {
            argsOf($x,0);
            return $this->invoke((string)$x->name==='ob_start' ? 'FixtureBuffer::start()' : 'FixtureBuffer::take()',[]);
        }
        // A UUID-suffixed test directory is passed to the application as
        // an explicit path. Keep it in the same private root as tempnam().
        if (called($x,['storage_path']) && count($x->args)===1 &&
            ($path=$x->args[0]->value ?? null) instanceof E\BinaryOp\Concat &&
            $path->left instanceof S\String_ && preg_match('~^app/[a-z0-9-]+-test-$~D',$path->left->value) &&
            $path->right instanceof E\MethodCall && $path->right->name instanceof Identifier &&
            (string)$path->right->name==='toString' && !$path->right->args &&
            $path->right->var instanceof E\StaticCall && $path->right->var->class instanceof Name &&
            $this->name($path->right->var->class)==='\\Illuminate\\Support\\Str' &&
            $path->right->var->name instanceof Identifier && (string)$path->right->var->name==='uuid' &&
            !$path->right->var->args) {
            argsOf($x,1);
            $this->hasTemporaryFile = $this->privateTemp = true;
            return $this->invoke('TemporaryFiles::directory()."/".basename($args[0])',[$this->value($path)]);
        }
        if (called($x,['sys_get_temp_dir'])) {
            argsOf($x,0);
            $this->hasTemporaryFile = true;
            return $this->invoke('TemporaryFiles::directory()',[]);
        }
        if (called($x,['getimagesize','mime_content_type'])) {
            [$path] = argsOf($x,1);
            $this->privateTemp = true;
            return $this->invoke('\\'.$x->name.'(localImagePath($args[0]))',[$this->value($path)]);
        }
        if (called($x,['imagejpeg','imagepng','imagegif','imagewebp'])) {
            $count = count($x->args);
            must($count>=1 && $count<=4,$x,'image encoder arguments');
            $args = argsOf($x,$count);
            $values = array_map($this->value(...),$args);
            if ($count>1 && $args[1] instanceof E\ConstFetch && (string)$args[1]->name==='null') {
                return $this->invoke('FixtureBuffer::output(\\'.$x->name.'(...),...$args)',$values);
            }
            if ($count===1) return $this->invoke('FixtureBuffer::output(\\'.$x->name.'(...),$args[0])',$values);
            must($this->hasTemporaryFile && !$args[1] instanceof S\String_,$x,'image outside temporary fixture');
            return $this->invoke('TemporaryFiles::image(\\'.$x->name.'(...),...$args)',$values);
        }
        if (called($x,['stream_wrapper_register','stream_wrapper_unregister'])) {
            $register=called($x,['stream_wrapper_register']);
            $args=argsOf($x,$register?2:1);
            must($args[0] instanceof S\String_ && preg_match('/^[a-z][a-z0-9]{2,40}$/D',$args[0]->value),
                $x,'fixture protocol');
            if (!$register) return $this->invoke('FixtureStreams::remove($args[0])',[$this->value($args[0])]);
            $class=$args[1];
            must($class instanceof E\ClassConstFetch && $class->class instanceof Name && $class->class->isUnqualified() &&
                $class->name instanceof Identifier && (string)$class->name==='class' &&
                ($double=$this->namedDoubles[strtolower((string)$class->class)] ?? null) &&
                $double->isFinal() && !$double->extends && $double->getMethod('stream_open') &&
                $double->getMethod('stream_read'),$x,'local stream double');
            return $this->invoke('FixtureStreams::install($args[0],$args[1])',array_map($this->value(...),$args));
        }
        if (called($x,['fopen'])) {
            [$path,$mode] = argsOf($x,2);
            $values = [$this->value($path),$this->value($mode)];
            if ($path instanceof S\String_ && preg_match('~^[a-z][a-z0-9]{2,40}://[a-zA-Z0-9_-]+$~D',$path->value) &&
                !str_starts_with($path->value,'php://') && $mode instanceof S\String_ && $mode->value==='rb')
                return $this->invoke('FixtureStreams::readFixture($args[0])',[$values[0]]);
            if ($mode instanceof S\String_ && $mode->value==='r' && $path instanceof E\Variable && !$this->hasTemporaryFile)
                return $this->invoke('FixtureStreams::openCsv($args[0])',[$values[0]]);
            $memory = $path instanceof S\String_ && in_array($path->value,['php://memory','php://temp'],true);
            must(($memory || ($this->hasTemporaryFile && !$path instanceof S\String_)) &&
                $mode instanceof S\String_ && preg_match('/^[rwa](?:b?\+?|\+b)$/D',$mode->value),
                $x,'expected a temporary stream');
            return $this->invoke('FixtureStreams::'.($memory?'open':'openFile').'($args[0],$args[1])',$values);
        }
        if (called($x,['fwrite']) && count($x->args)===2 &&
            ($x->args[0]->value ?? null) instanceof E\ConstFetch && (string)$x->args[0]->value->name==='STDERR') {
            [, $message] = argsOf($x,2);
            return $this->invoke('fwrite(STDERR,$args[0])',[$this->value($message)]);
        }
        if (called($x,['fputcsv']) && count($x->args)===3 && (string)$x->args[2]->name==='escape') {
            $args=clone $x;
            $escape=array_pop($args->args);
            must(!$escape->byRef && !$escape->unpack,$x,'literal csv options');
            [$handle,$row]=argsOf($args,2);
            return $this->invoke('fputcsv(FixtureStreams::check($args[0]),$args[1],escape:$args[2])',
                [$this->value($handle),$this->value($row),$this->value($escape->value)]);
        }
        if (called($x,['fgets','ftruncate','fputcsv','fgetcsv','rewind','stream_get_contents','fclose','fwrite','fread','fseek','ftell','feof'])) {
            $args = argsOf($x,count($x->args));
            must((bool)$args,$x,'expected a stream');
            $parts = ['FixtureStreams::check($args[0])'];
            foreach (array_keys(array_slice($args,1,null,true)) as $i) $parts[] = '$args['.$i.']';
            return $this->invoke('\\'.$x->name.'('.implode(',',$parts).')',array_map($this->value(...),$args));
        }
        if (called($x,['imagecreatefrompng']) && $this->hasTemporaryFile) {
            return $this->invoke('TemporaryFiles::readPng($args[0])',[$this->value(argsOf($x,1)[0])]);
        }
        if (called($x,['tempnam'])) {
            [$dir,$prefix] = argsOf($x,2);
            must(called($dir,['sys_get_temp_dir']) && !$dir->args,$x,'custom temporary directory');
            $value = $this->invoke('TemporaryFiles::create($args[0])',[$this->value($prefix)]);
            $this->hasTemporaryFile = true;
            return $value;
        }
        if (called($x,['chmod'])) {
            [$path,$mode] = argsOf($x,2);
            if ($this->fakeDisk && $mode instanceof S\Int_ && in_array($mode->value,[0,0644],true))
                return $this->invoke('chmod(testDiskPath($args[0]),'.$mode->value.')',[$this->value($path)]);
            must($mode instanceof S\Int_ && in_array($mode->value,[0600,0700],true) && $this->hasTemporaryFile,
                $x,'private fixture permissions');
            $this->privateTemp = true;
            return $this->invoke('TemporaryFiles::permissions($args[0],'.$mode->value.')',[$this->value($path)]);
        }
        if (called($x,['copy'])) {
            [$from,$to] = argsOf($x,2);
            $values = [$this->value($from),$this->value($to)];
            $this->temporaryPath($x,'copy');
            return $this->invoke('TemporaryFiles::copyLocal(...$args)',$values);
        }
        if (called($x,['storage_path']) && ($x->args[0]->value ?? null) instanceof S\String_ &&
            str_starts_with($x->args[0]->value->value,'framework/testing/disks/')) $this->testingLinks = true;
        if ($this->testingLinks && called($x,['symlink'])) {
            return $this->invoke('symlink(testDiskPath($args[0]),testDiskPath($args[1]))',array_map($this->value(...),argsOf($x,2)));
        }
        if (called($x,['symlink']) && $this->hasTemporaryFile) {
            $this->privateTemp = true;
            return $this->invoke('TemporaryFiles::linkDirectory($args[0],$args[1])',array_map($this->value(...),argsOf($x,2)));
        }
        if (called($x,['touch']) && count($x->args)===2 && !$this->fakeDisk && $this->hasTemporaryFile) {
            return $this->invoke('TemporaryFiles::dateDirectory($args[0],$args[1])',array_map($this->value(...),argsOf($x,2)));
        }
        if (called($x,['touch'])) {
            if ($this->fakeDisk && count($x->args)===2) {
                return $this->invoke('touch(testDiskPath($args[0]),$args[1])',array_map($this->value(...),argsOf($x,2)));
            }
            [$path] = argsOf($x,1);
            $file = $this->value($path);
            $this->temporaryPath($x,'touch');
            return $this->invoke('TemporaryFiles::touch($args[0])',[$file]);
        }
        if (called($x,['file_put_contents'])) {
            [$path,$contents] = argsOf($x,2);
            $args = [$this->value($path),$this->value($contents)];
            if (!$this->hasTemporaryFile && $path instanceof E\Variable && $contents instanceof E\Variable &&
                $this->inTemporaryWriter) $this->hasTemporaryFile=$this->privateTemp=true;
            if ($this->writesItself()) return $this->invoke('\\file_put_contents($args[0],$args[1])',$args);
            $this->temporaryPath($x,'write');
            return $this->invoke('TemporaryFiles::write($args[0],$args[1])',$args);
        }
        if ($x instanceof E\ErrorSuppress && $x->expr instanceof E\MethodCall &&
            $x->expr->name instanceof Identifier && (string)$x->expr->name==='loadXML' && count($x->expr->args)===1) {
            [$xml]=argsOf($x->expr,1);
            return $this->invoke('(static fn(\DOMDocument $doc,string $xml)=>@$doc->loadXML($xml))(...$args)',
                [$this->value($x->expr->var),$this->value($xml)]);
        }
        if ($x instanceof E\ErrorSuppress && called($x->expr,['mkdir'])) {
            $args = argsOf($x->expr,count($x->expr->args));
            must(count($args)>=1 && count($args)<=3,$x,'directory arguments');
            $this->temporaryPath($x,'directory');
            return $this->invoke('@TemporaryFiles::makeDirectory(...$args)',array_map($this->value(...),$args));
        }
        if (called($x,['mkdir'])) {
            $count = count($x->args);
            must($count>=1 && $count<=3,$x,'directory arguments');
            $values = array_map($this->value(...),argsOf($x,$count));
            if ($x->args[0]->value instanceof S\String_ && $x->args[0]->value->value==='/tmp')
                return $this->invoke('(is_dir("/tmp") ?: throw new \LogicException("Missing system temp directory"))',[]);
            if ($this->writesItself()) return $this->invoke('\\mkdir(...$args)',$values);
            $this->temporaryPath($x,'directory');
            return $this->invoke('TemporaryFiles::makeDirectory(...$args)',$values);
        }
        if (called($x,['rmdir']) || ($x instanceof E\ErrorSuppress && called($x->expr,['rmdir']))) {
            $quiet = $x instanceof E\ErrorSuppress;
            [$path] = argsOf($quiet ? $x->expr : $x,1);
            $arg = $this->value($path);
            $this->temporaryPath($x,'directory');
            return $this->invoke('TemporaryFiles::removeDirectory($args[0],'.($quiet?'true':'false').')',[$arg]);
        }
        if (called($x,['unlink']) || ($x instanceof E\ErrorSuppress && called($x->expr,['unlink']))) {
            $quiet = $x instanceof E\ErrorSuppress;
            [$path] = argsOf($quiet ? $x->expr : $x,1);
            $arg = $this->value($path);
            if ($this->testingLinks && !$quiet) return $this->invoke('removeTestingLink($args[0])',[$arg]);
            if ($this->fakeDisk && !$quiet && !$this->hasTemporaryFile && $path instanceof E\Variable) {
                return $this->invoke('removeFakeDiskFile($args[0])',[$arg]);
            }
            if (!$this->hasTemporaryFile) {
                // Exporters can return the private path directly or in a result array.
                // Suppression never bypasses TemporaryFiles::check at runtime.
                $returned = $quiet && ($path instanceof E\Variable ||
                    ($path instanceof E\ArrayDimFetch && $path->var instanceof E\Variable &&
                        $path->dim instanceof S\String_ && in_array($path->dim->value,['path','tmpPath'],true)));
                $base=$path instanceof E\BinaryOp\Concat && $path->right instanceof S\String_ &&
                    preg_match('/^\.[a-z0-9.]+$/iD',$path->right->value) ? $path->left : $path;
                $fixture=$base instanceof E\PropertyFetch && $base->var instanceof E\Variable &&
                    $base->var->name==='this' && $base->name instanceof Identifier && (string)$base->name==='fixturePath';
                must($this->testingApi || $returned || $fixture || ($path instanceof E\Variable && $path->getAttribute("exportPath")) || ($path instanceof E\PropertyFetch && $path->name instanceof Identifier &&
                    (string)$path->name==='tempFilePath'),$x,'unlink outside temporary fixture');
                $this->privateTemp = true;
            }
            return $this->invoke('TemporaryFiles::remove($args[0],'.($quiet?'true':'false').')',[$arg]);
        }
        if (called($x,['file'])) {
            $args = argsOf($x,count($x->args)===2 ? 2 : 1);
            return $this->invoke('readLocalLines(...$args)',array_map($this->value(...),$args));
        }
        if (called($x,['hash_file'])) {
            [$algorithm,$path]=argsOf($x,2);
            must($algorithm instanceof S\String_ && $algorithm->value==='sha256',$x,'expected local SHA-256 digest');
            return $this->invoke('localSha256($args[0])',[$this->value($path)]);
        }
        if (called($x,['md5_file'])) {
            [$path] = argsOf($x,1);
            return $this->invoke('localFileDigest($args[0])',[$this->value($path)]);
        }
        if ($x instanceof E\ErrorSuppress && called($x->expr,['filesize'])) {
            [$file]=argsOf($x->expr,1);
            return $this->invoke('(stream_is_local($args[0]) && !str_contains($args[0],"://") ? @filesize($args[0]) : false)',[$this->value($file)]);
        }
        if ($x instanceof E\ErrorSuppress && called($x->expr,['file_get_contents'])) {
            [$file] = argsOf($x->expr,1);
            return $this->invoke('optionalLocalFile($args[0])',[$this->value($file)]);
        }
        if (called($x,['file_get_contents'])) {
            if (count($x->args)===2 && (string)$x->args[1]->name==='length' && !$x->args[0]->name &&
                !$x->args[0]->unpack && !$x->args[1]->unpack && !$x->args[0]->byRef && !$x->args[1]->byRef) {
                return $this->invoke('readLocalFile($args[0],0,$args[1])',
                    [$this->value($x->args[0]->value),$this->value($x->args[1]->value)]);
            }
            if (count($x->args)===5) {
                [$path,$include,$context,$offset,$length] = argsOf($x,5);
                must($include instanceof E\ConstFetch && strtolower((string)$include->name)==='false' &&
                    $context instanceof E\ConstFetch && strtolower((string)$context->name)==='null',$x,'local reads only');
                return $this->invoke('readLocalFile(...$args)',[$this->value($path),$this->value($offset),$this->value($length)]);
            }
            [$path] = argsOf($x,1);
            return $this->invoke('readLocalFile($args[0])',[$this->value($path)]);
        }
        if (called($x,['str_contains']) && count($x->args)===2 &&
            !$x->args[0]->name && !$x->args[1]->name && !$x->args[0]->unpack && !$x->args[1]->unpack) {
            [$haystack,$needle] = argsOf($x,2);
            $id = count($this->lines);
            $left = $this->value($haystack);
            $right = $this->value($needle);
            if ($this->testingApi) {
                $this->lines[] = "let _contains_$id = Bool(text_contains($left, $right));";
                return "_contains_$id";
            }
            $this->lines[] = "let _contains_$id = match ($left, $right) {";
            $this->lines[] = '(a @ Text(_), b @ Text(_)) => Bool(a.check("toContain", &b)?),';
            $this->lines[] = '(a, b) => {';
            $fallback = $this->invoke('\\str_contains($args[0],$args[1])',['a','b']);
            $this->lines[] = $fallback.' } };';
            return "_contains_$id";
        }
        if (called($x,['var_export']) && count($x->args)===2) {
            [$input,$flag] = argsOf($x,2);
            must($flag instanceof E\ConstFetch && strtolower((string)$flag->name)==='true',$flag,'output not supported');
            return $this->call('\\var_export',$x);
        }
        if (called($x,['preg_match','preg_match_all']) && count($x->args)>=3) {
            $target = $x->args[2]->value;
            must($target instanceof E\Variable && is_string($target->name) && isset($this->references[$target->name]),
                $x,'regex expression requires a shared local');
            return $this->captureMatches($x);
        }
        if (called($x,['preg_match','preg_match_all']) && count($x->args)===2) {
            return $this->call('\\'.$x->name,$x);
        }
        if (called($x,['preg_replace','str_ireplace']) && count($x->args) <= ((string)$x->name==='preg_replace' ? 4 : 3)) {
            return $this->call('\\'.$x->name,$x);
        }
        if (called($x,self::ARRAY_CALLBACKS) && $x->isFirstClassCallable()) {
            return $this->invoke('\\'.$x->name.'(...)',[]);
        }
        if (called($x,['array_reduce'])) {
            must(in_array(count($x->args),[2,3],true),$x,'array_reduce arguments');
            $callback = argsOf($x,count($x->args))[1];
            must($callback instanceof E\Closure || $callback instanceof E\ArrowFunction,$x,'array_reduce callback');
            return $this->call('\\array_reduce',$x);
        }
        if (called($x,['array_filter','array_map'])) {
            $filter = (string)$x->name==='array_filter';
            $count = count($x->args);
            must($filter ? $count>=1 && $count<=3 : $count>=2,$x,'array callback arguments');
            $args = argsOf($x,$count);
            $index = $filter ? 1 : 0;
            $callback = $args[$index] ?? null;
            // Keep a strict string comparison over explode() in Rust. Registering
            // a new PHP closure for every input retains it for the entire case.
            if ($filter && $count===2 && called($args[0],['explode']) &&
                $callback instanceof E\ArrowFunction && !$callback->attrGroups && !$callback->byRef &&
                count($callback->params)===1 && !($param=$callback->params[0])->byRef &&
                !$param->variadic && !$param->attrGroups && !$param->default &&
                (!$param->type || ($param->type instanceof Identifier && (string)$param->type==='string')) &&
                (!$callback->returnType || ($callback->returnType instanceof Identifier && (string)$callback->returnType==='bool')) &&
                (($test=$callback->expr) instanceof E\BinaryOp\NotIdentical || $test instanceof E\BinaryOp\Identical) &&
                $test->left instanceof E\Variable && $test->left->name===$param->var->name && $test->right instanceof S\String_) {
                $source=$this->value($args[0]);
                $literal=$this->value($test->right);
                $op=$test instanceof E\BinaryOp\Identical ? '==' : '!=';
                $temp='_filtered_'.count($this->lines);
                $this->lines[]="let Array(mut $temp) = $source else { return Err(\"expected explode array\".into()); };";
                $this->lines[]="let {$temp}_literal = $literal;";
                $this->lines[]="$temp.retain(|(_, value)| value $op &{$temp}_literal);";
                return "Array($temp)";
            }
            if ($callback instanceof S\String_ && isset($this->helpers[$callback->value])) {
                $args[$index] = new E\FuncCall(new Name($callback->value),[new PhpParser\Node\VariadicPlaceholder]);
                $values = array_map($this->value(...),$args);
                return $this->invoke('\\'.$x->name.'(...$args)',$values);
            }
            if (!$filter && $count===2 && (($callback instanceof S\String_ && $callback->value==='unlink') ||
                (called($callback,['unlink']) && $callback->isFirstClassCallable()))) {
                $paths = $this->value($args[1]);
                $this->temporaryPath($x,'unlink');
                return $this->invoke('array_map(static fn($p)=>TemporaryFiles::remove($p,false),$args[0])',[$paths]);
            }
            if ($callback instanceof E\Variable || $callback instanceof E\PropertyFetch) {
                // A runtime string must not select an arbitrary PHP function.
                $values = $slots = [];
                foreach ($args as $i=>$arg) {
                    $value = $this->value($arg);
                    $values[] = $i===$index ? $this->invoke('asClosure($args[0])',[$value]) : $value;
                    $slots[] = '$args['.$i.']';
                }
                return $this->invoke('\\'.$x->name.'('.implode(',',$slots).')',$values);
            }
            if ($filter || !$callback instanceof E\ArrowFunction || $count!==2 || count($callback->params)!==1) {
                must(!$callback || $callback instanceof E\Closure || $callback instanceof E\ArrowFunction ||
                    ($callback instanceof E\ConstFetch && strtolower((string)$callback->name)==='null') ||
                    ($callback instanceof S\String_ && in_array($callback->value,self::ARRAY_CALLBACKS,true)) ||
                    ($callback instanceof E\StaticCall && $callback->class instanceof Name &&
                        $callback->name instanceof Identifier && $callback->isFirstClassCallable()) ||
                    ($callback instanceof E\FuncCall && $callback->name instanceof Name &&
                        $callback->name->isUnqualified() && isset($this->helpers[(string)$callback->name]) &&
                        $callback->isFirstClassCallable()) ||
                    (called($callback,self::ARRAY_CALLBACKS) && $callback->isFirstClassCallable()),$x,'unsupported array callback');
                return $this->call('\\'.$x->name,$x);
            }
            // A body that calls PHP would cross the bridge for each item. Map in PHP when it can.
            if ($this->callsPhp([$callback->expr]) && ($native=$this->nativeClosure($callback))!==null)
                return $this->invoke('\\array_map($args[0], $args[1])',[$native,$this->value($args[1])]);
            $array = $args[1];
            must(!$callback->attrGroups && !$callback->byRef,$x,'unsupported array_map callback');
            $param = $callback->params[0];
            must(!$param->byRef && !$param->variadic && !$param->attrGroups,$param,'callback parameter');
            // PHP creates the arrow function before evaluating the input array.
            $snapshots = [];
            foreach ($this->references as $name=>$slot) {
                if (($this->variables[$name] ?? null)===$slot) $snapshots[$name] = $this->localValue($name);
            }
            $source = $this->value($array);
            $temp = '_mapped_'.count($this->lines);
            $this->lines[] = "let $temp = $source.map_values(|{$temp}_element| -> Result<Value> {";
            $saved = $this->variables;
            $this->variables = $snapshots + $saved;
            $value = $this->checkedType($param->type,$temp.'_element');
            $this->variables[$param->var->name] = $value;
            $mapped = $this->checkedType($callback->returnType,$this->value($callback->expr));
            $this->variables = $saved;
            $this->lines[] = 'Ok('.$mapped.') })?;';
            return $temp;
        }
        if ($x instanceof E\FuncCall && called($x,self::FUNCTIONS)) {
            return $this->call('\\'.$x->name,$x);
        }
        // compact('name', 'email') is an array of those variables.
        if (called($x,['compact']) && $x->args && array_all($x->args,static fn($arg)=>$arg instanceof PhpParser\Node\Arg && !$arg->unpack && $arg->value instanceof S\String_ && isset($arg->value->value)))
            return $this->value(new E\Array_(array_map(static fn($arg)=>new PhpParser\Node\ArrayItem(new E\Variable($arg->value->value,$arg->getAttributes()),$arg->value),$x->args),$x->getAttributes()));
        if ($x instanceof E\Cast\String_) return $this->invoke('(string)$args[0]',[$this->value($x->expr)]);
        if ($x instanceof E\Cast\Bool_) return 'Bool(('.$this->value($x->expr).').truthy())';
        if ($x instanceof E\Cast\Object_) return $this->invoke('(object)$args[0]',[$this->value($x->expr)]);
        if ($x instanceof E\Cast\Array_) return $this->invoke('(array)$args[0]',[$this->value($x->expr)]);
        if ($x instanceof E\Cast\Int_) return $this->invoke('(int)$args[0]',[$this->value($x->expr)]);
        if ($x instanceof E\Cast\Double) return $this->invoke('(float)$args[0]',[$this->value($x->expr)]);
        if ($x instanceof S\InterpolatedString) {
            $parts = [];
            foreach ($x->parts as $part) {
                $parts[] = $part instanceof PhpParser\Node\InterpolatedStringPart
                    ? $this->value(new S\String_($part->value))
                    : $this->invoke('(string)$args[0]',[$this->value($part)]);
            }
            return $this->invoke('implode("",$args)',$parts);
        }
        if ($x instanceof E\BinaryOp\Coalesce) {
            if ($x->left instanceof E\ArrayDimFetch && $x->left->var instanceof E\Variable &&
                in_array($x->left->var->name,['_SERVER','_ENV'],true) && $x->left->dim) {
                $lhs=$this->invoke('($'.$x->left->var->name.'[FixtureEnvironment::key($args[0])] ?? null)',[$this->value($x->left->dim)]);
            } else {
                // PHP's ?? guards the entire access path, including empty
                // intermediate arrays. Keep one PHP fallback for ArrayAccess.
                $steps=[];
                $isPlain=true;
                for ($root=$x->left; ; $root=$root->var) {
                    if ($root instanceof E\ArrayDimFetch && $root->dim) {
                        $isPlain=$isPlain && ($root->dim instanceof E\Variable && is_string($root->dim->name) || $root->dim instanceof S\Int_ || $root->dim instanceof S\String_);
                    } elseif (!($root instanceof E\PropertyFetch || $root instanceof E\NullsafePropertyFetch) || !$root->name instanceof Identifier ||
                        // value() reads the properties of the test itself.
                        $steps && $root->var instanceof E\Variable && $root->var->name==='this' ||
                        // PHP does not evaluate what is after a ?-> on null.
                        $root instanceof E\NullsafePropertyFetch && !$isPlain) break;
                    array_unshift($steps,$root);
                }
                if ($steps) {
                    $values=[$this->value($root)];
                    $path='$args[0]';
                    foreach ($steps as $step) {
                        if ($step instanceof E\ArrayDimFetch) {
                            $path.='[$args['.count($values).']]';
                            $values[]=$this->key($step->dim);
                        } else $path.=($step instanceof E\PropertyFetch ? '->' : '?->').$step->name;
                    }
                    $lhs=$this->invoke('('.$path.' ?? null)',$values);
                } else $lhs=$this->value($x->left);
            }
            // `?? null` adds nothing to a value that is already null when missing.
            if ($x->right instanceof E\ConstFetch && strtolower((string)$x->right->name)==='null') return $lhs;
            $temp = '_coalesce_'.count($this->lines);
            $this->lines[] = "let $temp = match $lhs { Null => {";
            $rhs = $this->onSomePaths($x->right,fn()=>$this->value($x->right));
            $this->lines[] = $rhs.' }, found => found };';
            return $temp;
        }
        if ($x instanceof E\BinaryOp) {
            $symbol = $x->getOperatorSigil();
            // A plain shared variable is fetched when PHP executes the binary operation.
            // Calls on the right can change that local before the operation runs.
            if ($x->left instanceof E\Variable && is_string($x->left->name) &&
                (isset($this->references[$x->left->name]) || $this->writesTo($x->left,$x->right))) {
                $rhs = $this->value($x->right);
                $lhs = $this->value($x->left);
            } else {
                $lhs = $this->value($x->left);
                $rhs = $this->value($x->right);
            }
            if ($this->calls && in_array($symbol,['+','-','.'],true)) {
                // Preserve PHP numeric strings, array union and Stringable conversions.
                return $this->invoke('($args[0] '.$symbol.' $args[1])',[$lhs,$rhs]);
            }
            if (in_array($symbol,['*','/','%','**','>','>=','<','<=','==','!=','<=>','|','&','^','>>','<<'],true)) {
                return $this->invoke('($args[0] '.$symbol.' $args[1])',[$lhs,$rhs]);
            }
            $operation = match ($x->getType()) {
                'Expr_BinaryOp_Concat'=>'concat','Expr_BinaryOp_Plus'=>'plus','Expr_BinaryOp_Minus'=>'minus',
                'Expr_BinaryOp_Identical'=>'same','Expr_BinaryOp_NotIdentical'=>'different',default=>null,
            };
            must($operation !== null,$x,'unsupported binary operation');
            return $lhs.'.binary("'.$operation.'", '.$rhs.')?';
        }
        if ($x instanceof E\Variable && is_string($x->name)) {
            must(isset($this->variables[$x->name]),$x,'unknown variable');
            return $this->localValue($x->name);
        }
        // An entry of what the cache has, in one step: whether the whole is an array or a collection may not be known.
        if ($x instanceof E\ArrayDimFetch && $x->dim && $x->var instanceof E\StaticCall && $x->var->class instanceof Name && !$x->var->isFirstClassCallable() &&
            in_array($x->var->class->toString(),['Illuminate\Support\Facades\Cache','Cache'],true) && $x->var->name instanceof PhpParser\Node\Identifier &&
            $x->var->name->toString()==='get' && count($x->var->args)===1 && !$x->var->args[0]->unpack && !$x->var->args[0]->name) {
            return $this->invoke('\Illuminate\Support\Facades\Cache::get($args[0])[$args[1]]',[$this->value($x->var->args[0]->value),$this->value($x->dim)]);
        }
        if ($x instanceof E\ArrayDimFetch && $x->dim) {
            $base = $this->value($x->var);
            // Reading an offset needs only a borrow of a plain Rust local.
            if (preg_match('/^(_[a-zA-Z0-9_]+)\\.clone\\(\\)$/D',$base,$local)) $base = $local[1];
            $key = $this->key($x->dim);
            return $this->readOffset($base,$key);
        }
        if ($x instanceof E\Array_) {
            // Let PHP evaluate colliding keys in order, preserving effects of
            // overwritten values and the insertion position of the first key.
            $seen = [];
            $index = 0;
            $phpArray = false;
            foreach ($x->items as $item) {
                if (!$item || $item->unpack || ($item->key && !$this->simpleKey($item->key))) {
                    $phpArray = true;
                    break;
                }
                $key = $item->key?->value ?? $index;
                if (isset($seen[$key])) {
                    $phpArray = true;
                    break;
                }
                $seen[$key] = true;
                if (is_int($key)) $index = max($index,$key+1);
            }
            if ($phpArray) {
                $values = $parts = [];
                foreach ($x->items as $item) {
                    must($item && !$item->byRef,$x,'reference in array');
                    $key = '';
                    // PHP reads a variable of the key after it has the value.
                    if ($item->key instanceof E\Variable && $this->writesTo($item->key,$item->value)) {
                        $parts[] = '$args['.(count($values)+1).'] => $args['.count($values).']';
                        $values[] = $this->value($item->value);
                        $values[] = $this->value($item->key);
                        continue;
                    }
                    if ($item->key) {
                        $key = '$args['.count($values).'] => ';
                        $values[] = $this->value($item->key);
                    }
                    $parts[] = $key.($item->unpack?'...':'').'$args['.count($values).']';
                    $values[] = $this->value($item->value);
                }
                return $this->invoke('['.implode(',',$parts).']',$values);
            }
            $entries = [];
            $index = 0;
            foreach ($x->items as $item) {
                must($item && !$item->byRef && !$item->unpack,$x,'array spread or reference');
                $key = $item->key ? $this->key($item->key) : 'Int('.$index.')';
                if (!$item->key) ++$index;
                elseif ($item->key instanceof S\Int_) $index = max($index,$item->key->value+1);
                $entries[] = '('.$key.', '.$this->arrayEntry($item->value).')';
            }
            return 'Array(vec!['.implode(', ',$entries).'])';
        }
        if (called($x,['constant']) && count($x->args)===1 &&
            ($argument=$x->args[0]->value ?? null) instanceof E\BinaryOp\Concat &&
            $argument->left instanceof E\BinaryOp\Concat && $argument->left->right instanceof S\String_ &&
            $argument->left->right->value==='::' && $argument->left->left instanceof E\ClassConstFetch &&
            $argument->left->left->name instanceof Identifier && (string)$argument->left->left->name==='class') {
            argsOf($x,1);
            $x = new E\ClassConstFetch($argument->left->left->class,$argument->right,$x->getAttributes());
        }
        if ($x instanceof E\ClassConstFetch && $x->class instanceof Name && $x->name instanceof E &&
            isset($this->enumSources[ltrim($this->name($x->class,true),'\\')])) {
            $class = ltrim($this->name($x->class,true),'\\');
            $this->sourceHashes[$class] = $this->enumSources[$class][0];
            return $this->invoke('enumCaseNamed(\\'.$class.'::class,$args[0])',[$this->value($x->name)]);
        }
        if ($x instanceof E\ClassConstFetch && $x->class instanceof E && $x->name instanceof Identifier &&
            (string)$x->name==='class') {
            return $this->invoke('$args[0]::class',[$this->value($x->class)]);
        }
        if ($x instanceof E\StaticCall && $x->class instanceof E\MethodCall &&
            $x->class->name instanceof Identifier && (string)$x->class->name==='modelClass' &&
            $x->name instanceof Identifier && (string)$x->name==='query' && !$x->args) {
            return $this->invoke('modelClass($args[0])::query()',[$this->value($x->class)]);
        }
        if ($x instanceof E\StaticCall && ($x->class instanceof E\Variable ||
            ($x->class instanceof E\MethodCall && $x->class->name instanceof Identifier && (string)$x->class->name==='schemaFor')) &&
            $x->name instanceof Identifier && in_array((string)$x->name,['model','type',...projectNames('schema_methods')],true) && !$x->args) {
            return $this->invoke('schemaClass($args[0])::'.$x->name.'()',[$this->value($x->class)]);
        }
        if ($x instanceof E\StaticCall && $x->name instanceof Identifier &&
            ($x->class instanceof E\Variable || called($x->class,['config'])) &&
            in_array((string)$x->name,['retrieved','created','updated','saved','creating','updating','deleting'],true)) {
            [$listener] = argsOf($x,1);
            return $this->invoke('modelClass($args[0])::'.$x->name.'(asClosure($args[1]))',
                [$this->value($x->class),$this->value($listener)]);
        }
        if ($x instanceof E\StaticCall && $x->class instanceof E\Variable && $x->name instanceof Identifier &&
            in_array((string)$x->name,projectNames('seeder_methods'),true) && !$x->args) {
            return $this->invoke('(is_string($args[0]) && is_subclass_of($args[0],\\Illuminate\\Database\\Seeder::class)'.
                ' ? $args[0]::'.$x->name.'() : throw new \\PestRustUnit\\Stopped("Expected seeder class"))',[$this->value($x->class)]);
        }
        if ($x instanceof E\StaticCall && $x->class instanceof E\Variable && $x->name instanceof Identifier &&
            in_array((string)$x->name,['addGlobalScope','factory','withoutGlobalScopes'],true)) {
            must(!$x->isFirstClassCallable(),$x,'dynamic model callable');
            if ((string)$x->name==='addGlobalScope' && count($x->args)===1 &&
                ($x->args[0]->value ?? null) instanceof E\New_ && $x->args[0]->value->class instanceof E\Variable) {
                [$scope] = argsOf($x,1);
                $model = $this->value($x->class);
                $class = $this->value($scope->class);
                $instance = $this->call('new (scopeClass($args[0]))',$scope,[$class]);
                return $this->invoke('modelClass($args[0])::addGlobalScope($args[1])',[$model,$instance]);
            }
            return $this->call('modelClass($args[0])::'.$x->name,$x,[$this->value($x->class)]);
        }
        if ($x instanceof E\StaticCall && $x->class instanceof E\Variable && $x->name instanceof Identifier &&
            in_array((string)$x->name,['values','default','tryFrom','from'],true)) {
            $args = argsOf($x,in_array((string)$x->name,['tryFrom','from'],true) ? 1 : 0);
            $values = [$this->value($x->class)];
            if ($args) $values[] = $this->value($args[0]);
            return $this->invoke('(is_string($args[0]) && enum_exists($args[0]) ? $args[0]::'.$x->name.
                '('.($args?'$args[1]':'').') : throw new \\PestRustUnit\\Stopped("Expected enum class"))',$values);
        }
        if ($x instanceof E\StaticCall && $x->class instanceof E\Variable && $x->name instanceof Identifier &&
            !$x->args && in_array((string)$x->name,['query','cases'],true)) {
            $base = (string)$x->name==='query' ? '\\Illuminate\\Database\\Eloquent\\Model' : '\\UnitEnum';
            // $model::query() takes the class of an instance.
            $guard = 'is_subclass_of($args[0],'.$base.'::class)';
            return $this->invoke('('.$guard.' ? $args[0]::'.$x->name.'() : throw new \\PestRustUnit\\Stopped("Invalid service class"))',
                [$this->value($x->class)]);
        }
        if ($x instanceof E\StaticCall && $x->class instanceof Name && in_array((string)$x->class,['static','self'],true) &&
            $x->name instanceof Identifier && !$x->args && $this->required && !$this->expanding) {
            must(!preg_match('/^(assert|expect|mock|should|__|test)/i',(string)$x->name),$x,'trait test operation');
            $traits = array_map(fn($class)=>$this->name($class).'::class',$this->required);
            $this->context = true;
            return $this->invoke("traitFixture('".$x->name."',[".implode(',',$traits).'])',[]);
        }
        if ($x instanceof E\ClassConstFetch || $x instanceof E\StaticCall) {
            if ($x instanceof E\StaticCall && $x->class instanceof E\Variable &&
                $x->name instanceof E\Variable && !$x->args) {
                return $this->invoke('invokeEnumMethod($args[0],$args[1])',
                    [$this->value($x->class),$this->value($x->name)]);
            }
            if ($x instanceof E\ClassConstFetch && $x->class instanceof E\Variable &&
                $x->name instanceof Identifier && str_ends_with((string)$x->name,'_URL')) {
                return $this->invoke('applicationUrl($args[0],'.var_export((string)$x->name,true).')',[$this->value($x->class)]);
            }
            if ($x instanceof E\StaticCall && $x->class instanceof E\Variable && $x->name instanceof Identifier &&
                (string)$x->name==='create' && count($x->args)===2) {
                [$uri,$method]=argsOf($x,2);
                return $this->invoke('makeFormRequest(...$args)',[$this->value($x->class),$this->value($uri),$this->value($method)]);
            }
            if ($x instanceof E\StaticCall && $x->class instanceof E\StaticCall && $x->class->class instanceof E &&
                $x->name instanceof Identifier && (string)$x->name==='query' && !$x->args &&
                $x->class->name instanceof Identifier && (string)$x->class->name==='model' && !$x->class->args)
                return $this->invoke('(static fn(\LaravelJsonApi\Core\Schema\Schema $schema)=>modelClass($schema::model())::query())($args[0])',
                    [$this->value($x->class->class)]);
            if ($x instanceof E\StaticCall && $x->class instanceof E\Variable && $x->name instanceof Identifier &&
                in_array((string)$x->name,projectNames('static_methods'),true)) {
                return $this->call('fixtureStaticMethod($args[0],'.var_export((string)$x->name,true).')',$x,[$this->value($x->class)]);
            }
            // $seeder::definitions(): the class that the variable is of, or names. What takes an argument by reference
            // isn't known without the class.
            if ($x instanceof E\StaticCall && $x->class instanceof E\Variable && $x->name instanceof Identifier && !$x->isFirstClassCallable() &&
                (!$x->args || !isset($this->referenceMethods()[strtolower((string)$x->name)])) &&
                !preg_match('/^(assert|expect|test|mock|should)/i',(string)$x->name))
                return $this->call('$args[0]::'.$x->name,$x,[$this->value($x->class)]);
            must($x->class instanceof Name && $x->name instanceof Identifier,$x,'dynamic service');
            if ($x instanceof E\ClassConstFetch && (string)$x->name==='class') {
                // PHP resolves the name without loading the class.
                return 'class_name('.quoteRs(ltrim($this->name($x->class,true),'\\')).')';
            }
            $class = $this->name($x->class);
            $symbol = $class.'::'.$x->name;
            // Arr changes its first argument by reference. Preserve that write
            // independently of the method result (forget returns void).
            if ($x instanceof E\StaticCall && $class==='\\Illuminate\\Support\\Arr' &&
                in_array((string)$x->name,['set','forget','pull'],true)) {
                $args = argsOf($x,count($x->args));
                $target = $args[0] ?? null;
                if ($target instanceof E\PropertyFetch && $target->name instanceof Identifier) {
                    $args[0] = $target->var;
                    return $this->invoke($symbol.'($args[0]->'.$target->name.',...array_slice($args,1))',
                        array_map($this->value(...),$args));
                }
                must($target instanceof E\Variable && is_string($target->name),$x,'expected mutable array');
                $pair = $this->invoke('(static function($args) { $result = '.$symbol.
                    '($args[0],...array_slice($args,1)); return [$result,$args[0]]; })($args)',
                    array_map($this->value(...),$args));
                $local = '_array_out_'.count($this->lines);
                $this->lines[] = "let $local = $pair.get(&Int(1))?;";
                $this->assignLocal($target->name,$local);
                return $pair.'.get(&Int(0))?';
            }
            if ($x instanceof E\StaticCall && $symbol==='\\GuzzleHttp\\Middleware::history') {
                [$var] = argsOf($x,1);
                // Guzzle keeps a reference to a plain array.
                must(!$this->testingApi || !$var instanceof E\Variable || isset($this->references[$var->name]) || !(new PhpParser\NodeFinder)->findFirst([$this->caseBody],
                    static fn($node)=>$node instanceof E\Assign && $node->var instanceof E\Variable && $node->var->name===$var->name && $node->expr instanceof E\Array_),$x,'shared history list');
                if ($var instanceof E\Variable && is_string($var->name) && !isset($this->references[$var->name]))
                    return $this->invoke('(static fn(\ArrayObject $history)=>\GuzzleHttp\Middleware::history($history))($args[0])',
                        [$this->value($var)]);
                must($var instanceof E\Variable && is_string($var->name) && isset($this->references[$var->name]) &&
                    ($this->variables[$var->name] ?? null)===$this->references[$var->name],$x,'shared history list');
                $cell = $this->references[$var->name];
                $hook = '_history_'.count($this->lines);
                $this->lines[] = "let $hook = { let list = $cell.clone(); app.register(move |_, mut args| {";
                $this->lines[] = 'let mut items = list.borrow_mut();';
                $this->lines[] = 'if !items.is_list() { return Err("expected history list".into()); }';
                $this->lines[] = 'items.push_item(args.pop().ok_or("missing history entry")?)?; Ok(Null) }) };';
                return $this->invoke('recordHistory($args[0])',[$hook]);
            }
            if ($x instanceof E\StaticCall && $symbol==='\\Illuminate\\Support\\Facades\\Storage::fake') $this->fakeDisk = true;
            if ($x instanceof E\StaticCall && $symbol==='\\Tests\\Support\\TemporaryTestDirectory::path') {
                argsOf($x,1);
                $this->privateTemp = $this->hasTemporaryFile = true;
            }
            if ($x instanceof E\StaticCall && $this->isFacade($class) &&
                in_array((string)$x->name,['shouldHaveReceived','shouldNotHaveReceived'],true)) {
                return $this->spyCheck($x,$this->invoke($class.'::getFacadeRoot()',[]));
            }
            if ($x instanceof E\StaticCall && $this->isFacade($class) &&
                in_array((string)$x->name,['shouldReceive','shouldNotReceive','expects'],true)) {
                return $this->call($symbol,$x);
            }
            if ($class==='\\Illuminate\\Support\\Facades\\Auth' && $x instanceof E\StaticCall &&
                (string)$x->name==='shouldUse') {
                return $this->call($symbol,$x);
            }
            if ($class==='\\Workflow\\WorkflowStub' && $x instanceof E\StaticCall && (string)$x->name==='mock') {
                argsOf($x,2);
                return $this->call($symbol,$x);
            }
            if ($class==='\\Mockery' && $x instanceof E\StaticCall) {
                if ((string)$x->name==='capture') {
                    [$var]=argsOf($x,1);
                    must($var instanceof E\Variable && is_string($key=$var->name) &&
                        !isset($this->references[$key]),$x,'local mock capture');
                    $box=$this->invoke('(object)["value"=>$args[0]]',[isset($this->variables[$key])?$this->localValue($key):'Null']);
                    $cell='_promoted_'.count($this->lines);
                    $this->lines[]="let $cell = $box;";
                    $this->variables[$key]=$cell;
                    return $this->invoke('\Mockery::capture($args[0]->value)',[$cell.'.clone()']);
                }
                must(in_array((string)$x->name,['mock','spy','namedMock','any','type','on','subset','contains',
                    'anyOf','not','notAnyOf','pattern','mustBe','close'],true),$x,'unsupported Mockery operation');
                return $this->call($symbol,$x);
            }
            $args = [];
            if ($x instanceof E\StaticCall) {
                // Application guards can throw or return a business value.
                // They never count as a test assertion on their own.
                $guard = str_starts_with($class,'\\App\\') && str_starts_with((string)$x->name,'assert');
                if ((string)$x->name===(projectNames('connection_guard')[0] ?? null) && !$x->args &&
                    isset($this->connectionGuards[$key=ltrim($class,'\\')])) {
                    $this->sourceHashes[$key]=$this->connectionGuards[$key];
                    $guard=true;
                }
                // The component that Livewire::test() mounts has its own checks.
                $guard = $guard || ((string)$x->name==='test' && in_array($class,['\\Livewire\\Livewire','\\Livewire\\Volt\\Volt'],true));
                // One of the project that the application answers by its name.
                $guard = $guard || $this->browser?->portable && ($entry=$this->staticEntry($x)) && !$this->needsBody($entry,$x->args);
                must($guard || !preg_match('/^(assert|expect|test|mock|should)/i',(string)$x->name),$x,'test helper');
                if ($x->isFirstClassCallable()) {
                    must(!isset($this->referenceMethods()[strtolower((string)$x->name)]),$x,'method callable with possible reference parameters');
                    return $this->invoke($symbol.'(...)',[]);
                }
                if ($x->class instanceof Name) $this->keepsArguments($x->class,(string)$x->name,$x->args,$x);
                return $this->call($symbol,$x);
            }
            return $this->invoke($symbol,$args);
        }
        if ($x instanceof E\UnaryMinus && $x->expr instanceof S\Int_) return 'Int(-'.$x->expr->value.')';
        if ($x instanceof S\Float_ || ($x instanceof E\UnaryMinus && $x->expr instanceof S\Float_)) {
            $v = $x instanceof S\Float_ ? $x->value : -$x->expr->value;
            if ($this->testingApi && is_finite($v) && !($v===0.0 && fdiv(1,$v)<0)) return 'Float('.var_export($v,true).')';
            return 'Float(f64::from_bits(0x'.bin2hex(pack('E',$v)).'))';
        }
        if ($x instanceof E\UnaryMinus) return $this->invoke('(-$args[0])',[$this->value($x->expr)]);
        if ($x instanceof S\String_) {
            // Lines and tabs are written as they are in a string of Rust: a script of the browser has many.
            if (!preg_match('//u',$x->value) || preg_match('/[^\P{Cc}\t\n\r\x7f-\x{9f}]/u',$x->value)) return 'Text(vec!['.implode(',',unpack('C*',$x->value)).'])';
            return 'text('.quoteRs($x->value).')';
        }
        if ($x instanceof S\Int_) return 'Int('.$x->value.')';
        if ($x instanceof E\ConstFetch && $x->name->isUnqualified()) {
            if (in_array((string)$x->name,self::BUILTIN_CONSTANTS,true) && !isset($this->constants[(string)$x->name])) {
                return $this->invoke('\\'.$x->name,[]);
            }
            if (isset($this->constants[(string)$x->name])) return $this->value($this->constants[(string)$x->name]);
            $v = strtolower((string)$x->name);
            if ($v === 'null') return 'Null';
            if ($v === 'true' || $v === 'false') return "Bool($v)";
        }
        if ($x instanceof E\FuncCall && $x->name instanceof Name && $x->name->isUnqualified() &&
            isset($this->applicationFunctions[(string)$x->name])) {
            $name = (string)$x->name;
            $hash = $this->sourceHashes[$name.'()'] = $this->applicationFunctions[$name];
            return $this->call('applicationFunction('.var_export($name,true).','.var_export($hash,true).','.
                var_export($this->namespaced?$this->doubleNamespace:'',true).')',$x);
        }
        if (called($x,['env']) && !$this->namespaced && count($x->args)===2 &&
            ($x->args[0]->value ?? null) instanceof S\String_ && $x->args[0]->value->value==='TEST_TOKEN' &&
            ($x->args[1]->value ?? null) instanceof S\String_) {
            argsOf($x,2);
            return $this->call('\\env',$x);
        }
        if ($x instanceof E\FuncCall && $this->callableFunction($x)) return $this->call('\\'.$x->name->toString(),$x);
        if ($x instanceof E\ConstFetch && $this->builtInConstant((string)$x->name)) return $this->invoke('\\'.$x->name,[]);
        if ($x instanceof E\FuncCall && $x->name instanceof Name) throw new DomainException('unsupported function '.$x->name);
        throw new DomainException('line '.$x->getStartLine().' unsupported value '.$x->getType().($x instanceof E\ConstFetch ? ' '.$x->name : ''));
    }

    private function simpleKey($x): bool
    {
        return ($x instanceof S\Int_ && $x->value >= 0 && $x->value < PHP_INT_MAX) ||
            ($x instanceof S\String_ && !is_numeric($x->value));
    }

    private function key($x): string
    {
        $key = $this->value($x);
        // Let PHP apply its array key conversions, including numeric strings.
        return $this->simpleKey($x) ? $key : $this->invoke('(is_object($args[0]) ? $args[0] : array_key_first([$args[0] => true]))',[$key]);
    }

    private function capturedFixture(E $expr): bool
    {
        if (called($expr,['filter_var']) && count($expr->args)===2 && called($expr->args[0]->value,['env']) &&
            $expr->args[1]->value instanceof E\ConstFetch && (string)$expr->args[1]->value->name==='FILTER_VALIDATE_BOOL') return true;
        if ($expr->getAttribute('modelRegistration') || $expr->getAttribute('mappedTable')) return true;
        if (called($expr,['implode']) && count($expr->args)===2 &&
            $this->constantValue($expr->args[0]->value) && $this->constantValue($expr->args[1]->value)) return true;
        $new=$expr instanceof E\ClassConstFetch && $expr->name instanceof Identifier &&
            (string)$expr->name==='class' ? $expr->class : $expr;
        if ($new instanceof E\New_ && $new->class instanceof T\Class_ && !$new->class->extends &&
            !array_filter($new->args,fn($arg)=>!$this->constantValue($arg->value))) {
            $ctor=$new->class->getMethod('__construct');
            return (!$ctor || $ctor->stmts===[]) && !$new->class->getMethod('__destruct');
        }
        if (called($expr,['collect']) && !$expr->args) return true;
        if (!$expr instanceof E\Array_) return $this->constantValue($expr);
        foreach ($expr->items as $item) {
            if (!$item || $item->unpack || $item->byRef || ($item->key && !$this->constantValue($item->key)) ||
                !$this->capturedFixture($item->value)) return false;
        }
        return true;
    }

    private function constantValue(E $expr): bool
    {
        if ($expr instanceof E\ConstFetch && $expr->name->isUnqualified()) {
            return isset($this->constants[(string)$expr->name]) ||
                in_array((string)$expr->name,self::BUILTIN_CONSTANTS,true) || $this->literalValue($expr);
        }
        if ($expr instanceof E\BinaryOp && in_array($expr->getOperatorSigil(),['.','+','-','*','/','%','|','&'],true)) {
            return $this->constantValue($expr->left) && $this->constantValue($expr->right);
        }
        if ($expr instanceof E\Array_) {
            foreach ($expr->items as $item) {
                if (!$item || $item->unpack || $item->byRef || ($item->key && !$this->constantValue($item->key)) ||
                    !$this->constantValue($item->value)) return false;
            }
            return true;
        }
        return $this->literalValue($expr,true);
    }

    private function fixtureCertificate(E\FuncCall $call): string
    {
        $op = (string)$call->name;
        [$min,$max] = match ($op) {
            'sodium_crypto_sign_keypair'=>[0,0],
            'sodium_crypto_sign_publickey','sodium_crypto_sign_secretkey'=>[1,1],
            'sodium_crypto_sign_detached'=>[2,2],
            'openssl_pkcs12_read'=>[3,3],
            'openssl_pkey_new'=>[0,1],
            'openssl_pkey_get_details','openssl_pkey_get_private'=>[1,1],
            'openssl_csr_new','openssl_pkey_export','openssl_x509_export'=>[2,3],
            'openssl_csr_sign'=>[4,6],
            'openssl_x509_parse'=>[1,2],
            'openssl_verify','openssl_sign','openssl_pkcs12_export'=>[4,4],
        };
        must(count($call->args)>=$min && count($call->args)<=$max,$call,'certificate fixture signature');
        $output = in_array($op,['openssl_pkcs12_read','openssl_pkey_export','openssl_x509_export','openssl_pkcs12_export','openssl_sign'],true);
        if ($op==='openssl_csr_sign' && count($call->args)===4 && ($call->args[3]->name ?? null) instanceof Identifier &&
            (string)$call->args[3]->name==='days') {
            $call = clone $call;
            $call->args[3] = clone $call->args[3];
            $call->args[3]->name = null;
        }
        $args = argsOf($call,count($call->args));
        if ($output) {
            $target = $args[1] ?? null;
            must($target instanceof E\Variable && is_string($target->name),$call,'local certificate output required');
            array_splice($args,1,1);
        }
        $values = array_map($this->value(...),$args);
        // A key whose text is in the test is no secret. Any other comes from a call of this case.
        $key = match ($op) { 'openssl_sign'=>1, 'openssl_pkey_get_private'=>0, default=>null };
        if ($key!==null && $this->writtenKey($args[$key]))
            $values[$key] = $this->invoke('FixtureCertificates::written($args[0])',[$values[$key]]);
        $result = $this->invoke("FixtureCertificates::run('$op',\$args)",$values);
        if (!$output) return $result;
        $local = '_export_'.count($this->lines);
        // openssl_pkcs12_read() leaves the variable alone when it can't read the bundle.
        $before = $op==='openssl_pkcs12_read' && isset($this->variables[$target->name]) ? $this->localValue($target->name) : null;
        $this->lines[] = $before===null ? "let $local = $result.get(&Int(1))?;"
            : "let $local = if $result.get(&Int(0))? == Bool(true) { $result.get(&Int(1))? } else { $before };";
        $this->assignLocal($target->name,$local);
        return $result.'.get(&Int(0))?';
    }

    // A private key in PEM text: a literal, a constant of the file or a function that only returns one.
    private function writtenKey(E $x, int $depth = 0): bool
    {
        if ($x instanceof S\String_) return preg_match(self::PRIVATE_KEY,$x->value)===1;
        if ($depth>3) return false;
        if ($x instanceof E\BinaryOp\Concat) return $x->right instanceof S\String_ && $this->writtenKey($x->left,$depth+1);
        if ($x instanceof E\ConstFetch) return isset($this->constants[(string)$x->name]) && $this->writtenKey($this->constants[(string)$x->name],$depth+1);
        if (!$x instanceof E\FuncCall || !$x->name instanceof Name || $x->args) return false;
        $body = $this->helpers[(string)$x->name][0]->stmts ?? [];
        return count($body)===1 && $body[0] instanceof T\Return_ && $body[0]->expr && $this->writtenKey($body[0]->expr,$depth+1);
    }

    // PHP supplies regex captures by reference. Return both outputs in one call.
    private function captureMatches(E\FuncCall $call): string
    {
        must(count($call->args)<=5,$call,'regex signature');
        $args = argsOf($call,count($call->args));
        $target = $args[2];
        must($target instanceof E\Variable && is_string($target->name),$call,'regex capture target');
        // Keep file contents on the PHP side of the bridge. Only the captures
        // cross the pipe. Extra flags can have side effects, so preserve the
        // original evaluation order for calls with more arguments.
        $subject = $args[1];
        $read = count($args)===3 && $subject instanceof E\MethodCall &&
            $subject->name instanceof Identifier && (string)$subject->name==='getContents' &&
            !$subject->args && $subject->var instanceof E\Variable && is_string($subject->var->name) &&
            $subject->var->name!=='this';
        $values = [$this->value($args[0]),$this->value($read ? $subject->var : $subject)];
        foreach (array_slice($args,3) as $arg) $values[] = $this->value($arg);
        $source = $read ? '$args[1]->getContents()' : '$args[1]';
        $pair = $this->invoke('(static function($args) { $count = \\'.$call->name.
            '($args[0],'.$source.',$matches,...array_slice($args,2)); return [$count,$matches]; })($args)',$values);
        $local = '_matches_'.count($this->lines);
        $this->lines[] = "let $local = $pair.get(&Int(1))?;";
        $this->assignLocal($target->name,$local);
        return $pair.'.get(&Int(0))?';
    }

    private function assertionDetail(E\MethodCall $call, string $method, ?E $message): string
    {
        // A fluent chain starts at expect(), but each method identifier
        // retains its own source line. Synthetic nodes may lack that span.
        $line=$call->name->getStartLine();
        $detail = '"'.$method.' at PHP line '.($line>0 ? $line : $call->getStartLine());
        if ($message) {
            $text = $this->value($message);
            $local = '_message_'.count($this->lines);
            $this->lines[] = "let Text($local) = $text else { return Err(\"expected assertion message\".into()); };";
            $detail .= ' - {}", String::from_utf8_lossy(&'.$local.')';
        } else $detail .= '"';
        return $detail;
    }

    private function emitPredicate(E\MethodCall $call, string $predicate, string $detail, bool $negated): void
    {
        $id = spl_object_id($call);
        if (isset($this->oppositeChecks[$id])) {
            $label = $this->oppositeChecks[$id];
            unset($this->oppositeChecks[$id]);
            $failed = $negated ? $predicate : '!('.$predicate.')';
            if ($negated && str_starts_with($failed,'(') && str_ends_with($failed,')')) {
                $failed = substr($failed,1,-1);
            }
            $this->lines[] = "if $failed { break '$label true; }";
        } else {
            $this->lines[] = 'assert!('.($negated?'!':'').$predicate.', '.$detail.');';
        }
    }

    private array $fluentSubjects = [];

    // A closure captures its values when the argument is evaluated, before
    // the selector runs and before the first iteration of a sequence.
    private function fluentScope(E $fn): array
    {
        must(($fn instanceof E\Closure || $fn instanceof E\ArrowFunction) &&
            !$fn->byRef && !$fn->attrGroups,$fn,'expected inline expectation callback');
        $arrow = $fn instanceof E\ArrowFunction;
        $locals = $arrow ? $this->variables : [];
        $bindings = $arrow ? $this->fluentSubjects : [];
        $shared = [];
        foreach ($fn->uses ?? [] as $use) {
            $name = $use->var->name;
            if (isset($this->fluentSubjects[$name])) {
                must(!$use->byRef,$use,'shared expectation object');
                $bindings[$name] = $this->fluentSubjects[$name];
                continue;
            }
            must(isset($this->variables[$name]),$use,'unavailable capture');
            $locals[$name] = $this->variables[$name];
            if ($use->byRef) {
                must(($this->references[$name] ?? null)===$locals[$name],$use,'unbound shared capture');
                $shared[$name] = $locals[$name];
            }
        }
        foreach ($locals as $name=>$local) {
            if (!isset($shared[$name]) && ($this->references[$name] ?? null)===$local) {
                $locals[$name] = $this->localValue($name);
            }
        }
        return [$locals,$shared,$bindings];
    }

    private function fluentCallback(E $fn, array $subjects, array $scope, ?string $label): void
    {
        must(count($fn->params)<=count($subjects),$fn,'too many expectation parameters');
        $saved = [$this->variables,$this->references,$this->fluentSubjects];
        [$locals,$shared,$bindings] = $scope;
        foreach ($fn->params as $i=>$param) {
            must(!$param->byRef && !$param->variadic && !$param->default && !$param->attrGroups &&
                (!$param->type || ($param->type instanceof Identifier && in_array((string)$param->type,['mixed','object'],true)) ||
                 ($param->type instanceof Name && $this->name($param->type,true)==='\\Pest\\Expectation')),
                $param,'expected expectation parameter');
            $name = $param->var->name;
            unset($locals[$name],$shared[$name]);
            $bindings[$name] = $subjects[$i];
        }
        $body = $fn instanceof E\ArrowFunction ? [new T\Expression($fn->expr)] : $this->functionBody($fn->stmts);
        $last = array_key_last($body);
        if ($last!==null && $body[$last] instanceof T\Return_) {
            $return = array_pop($body);
            if ($return->expr) $body[] = new T\Expression($return->expr);
        }
        $body = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor()))->traverse($body);
        $rewrite = new class($bindings) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private array $bindings) {}
            public function enterNode(PhpParser\Node $node) {
                // The next inline callback gets a separate pass with its own bindings.
                if ($node instanceof PhpParser\Node\FunctionLike) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                if ($node instanceof T\Return_) throw new DomainException('early return in expectation callback');
                if (($node instanceof E\PropertyFetch || $node instanceof E\MethodCall) &&
                    $node->var instanceof E\Variable && is_string($node->var->name) &&
                    isset($this->bindings[$node->var->name])) {
                    $raw = new E\Variable('@fluent',['rustReceiver'=>$this->bindings[$node->var->name].'.clone()']);
                    if ($node instanceof E\PropertyFetch && $node->name instanceof Identifier &&
                        (string)$node->name==='value') return $raw;
                    $node->var = new E\FuncCall(new Name('expect'),[new PhpParser\Node\Arg($raw)]);
                }
                return null;
            }
        };
        $body = (new PhpParser\NodeTraverser($rewrite))->traverse($body);
        $guards = [];
        if ($label!==null) {
            foreach ($body as $stmt) {
                if (!$stmt instanceof T\Expression) throw new DomainException('unsupported negated callback statement');
                $node = $stmt->expr;
                if ($node instanceof E\Assign || $node instanceof E\PostInc || $node instanceof E\PreInc) continue;
                while ($node instanceof E\MethodCall || $node instanceof E\PropertyFetch) {
                    if ($node instanceof E\MethodCall && (string)$node->name!=='and') {
                        $guards[spl_object_id($node)] = $label;
                    }
                    $node = $node->var;
                }
                must(called($node,['expect']),$fn,'expected direct predicate in negated callback');
            }
            $this->oppositeChecks += $guards;
        }
        $this->variables = $locals;
        $this->fluentSubjects = $bindings;
        $checks = $this->checks;
        try {
            $this->prepareReferences($body,$shared);
            foreach ($body as $stmt) $this->statement($stmt);
            must($this->checks>$checks,$fn,'callback without expectations');
            must(!array_intersect_key($guards,$this->oppositeChecks),$fn,'unsupported negated callback predicate');
        } finally {
            $this->oppositeChecks = array_diff_key($this->oppositeChecks,$guards);
            [$this->variables,$this->references,$this->fluentSubjects] = $saved;
        }
    }

    private function fluentOperator(E\MethodCall $call, string $actual, string $method, ?string $label): void
    {
        $id = count($this->lines);
        if ($method==='when' || $method==='unless') {
            [$condition,$callback] = argsOf($call,2);
            $conditionValue = $this->value($condition);
            $scope = $this->fluentScope($callback);
            $test = $this->invoke('(static fn(callable|bool $c) => (bool)(is_callable($c) ? $c() : $c))($args[0])',
                [$conditionValue]);
            $this->lines[] = 'if '.$test.' == Bool('.($method==='when'?'true':'false').') {';
            $this->fluentCallback($callback,[$actual],$scope,$label);
            $this->lines[] = '}';
            return;
        }

        $sequence = $method==='sequence';
        $arms = $keys = $indices = [];
        if ($sequence) {
            $arms = argsOf($call,count($call->args));
            must((bool)$arms,$call,'empty sequence');
        } else {
            [$selector,$map] = argsOf($call,2);
            must($map instanceof E\Array_ && $map->items,$call,'expected literal match arms');
            $selection = $this->value($selector);
            $this->lines[] = "let _selector_$id = $selection;";
            foreach ($map->items as $item) {
                must($item && !$item->byRef && !$item->unpack,$call,'unsupported match arm');
                $arms[] = $item->value;
            }
        }
        // PHP evaluates all keys and literal expectations once before dispatch.
        $values = $scopes = [];
        foreach ($arms as $index=>$arm) {
            if (!$sequence) {
                $key = $map->items[$index]->key;
                $indices[] = ($key ? '$args['.count($keys).']=>' : '').$index;
                if ($key) $keys[] = $this->value($key);
            }
            if ($arm instanceof E\Closure || $arm instanceof E\ArrowFunction) {
                $scopes[$index] = $this->fluentScope($arm);
                continue;
            }
            $value = $this->value($arm);
            $values[$index] = "_expected_{$id}_$index";
            $this->lines[] = "let ".$values[$index]." = $value;";
        }
        if ($sequence) {
            $this->lines[] = "let mut _position_$id = 0usize;";
            $this->lines[] = "let mut _length_$id = 0usize;";
            $this->beginIteration($actual.'.clone()',$id,false);
            $this->lines[] = "_length_$id += 1;";
            $this->lines[] = "match _position_$id {";
        } else {
            $mapValue = $this->invoke('['.implode(',',$indices).']',$keys);
            $subject = $this->invoke('($args[0] instanceof \\Closure ? $args[0]() : $args[0])',["_selector_$id"]);
            $this->lines[] = "let Array(_choices_$id) = $mapValue else { return Err(\"invalid match map\".into()); };";
            $this->lines[] = "let mut _found_$id = false;";
            $this->lines[] = "for (_key_$id, _arm_$id) in _choices_$id {";
            $matches = $this->invoke('($args[0] == $args[1])',[$subject.'.clone()',"_key_$id"]);
            $this->lines[] = "if $matches != Bool(true) { continue; }";
            $this->lines[] = "_found_$id = true;";
            $this->lines[] = "match _arm_$id {";
        }
        foreach ($arms as $index=>$arm) {
            $this->lines[] = ($sequence ? $index : 'Int('.$index.')').' => {';
            $target = $sequence ? "_value_$id" : $actual;
            if (isset($values[$index])) {
                $expected = $values[$index];
                $dynamic = $this->invoke($sequence ? '($args[0] instanceof \\Closure)' : 'is_callable($args[0])',[$expected.'.clone()']);
                $this->lines[] = 'if '.$dynamic.' == Bool(true) { return Err("expected inline callback".into()); }';
                $same = $this->invoke('equality($args[0],"toEqual",$args[1])',
                    [$target.'.clone()',$expected.'.clone()']);
                $this->recordCheck();
                $this->lines[] = $label!==null ? "if $same == Bool(false) { break '$label true; }"
                    : 'assert_eq!('.$same.', Bool(true), "'.$method.' arm '.$index.'");';
                if (!$sequence) $this->lines[] = 'break;';
            } else {
                $this->fluentCallback($arm,$sequence ? [$target,"_key_$id"] : [$actual],$scopes[$index],$label);
            }
            if ($sequence) {
                $next = ($index+1)%count($arms);
                $position = $next && isset($values[$next]) ? 'if '.$values[$next].' == Null { 0 } else { '.$next.' }' : $next;
                $this->lines[] = "_position_$id = $position;";
            }
            $this->lines[] = '},';
        }
        $this->lines[] = '_ => unreachable!(), } }';
        if (!$sequence && $label!==null) {
            $this->lines[] = "if !_found_$id { break '$label true; }";
            return;
        }
        $this->lines[] = $sequence ? "assert!(_length_$id >= ".count($arms).', "sequence has too few items");'
            : "assert!(_found_$id, \"unhandled match value\");";
    }

    private function statement($stmt, $owner = null): void
    {
        if ($stmt instanceof T\Return_ && !$owner && $this->pageReturn) {
            [$label,$fn] = $this->pageReturn;
            $given = $this->givenBack($fn,$stmt->expr);
            $this->lines[] = $label===null ? "return Ok(Some($given));" : "break $label $given;";
            return;
        }
        // $GLOBALS['...Binaries'] and global $...Binaries share the same per-case registry.
        $target = $stmt instanceof T\Expression && $stmt->expr instanceof E\Assign ? $stmt->expr->var :
            ($stmt instanceof T\Foreach_ && $stmt->expr instanceof E\BinaryOp\Coalesce ? $stmt->expr->left : null);
        if ($target instanceof E\Variable && is_string($target->name) && $stmt instanceof T\Expression)
            $this->componentVariables[$target->name] = $this->isComponent($stmt->expr->expr);
        if ($this->testingApi && $target instanceof E\Variable && is_string($target->name) && $stmt instanceof T\Expression) {
            $this->responseVariables[$target->name] = $this->isResponse($stmt->expr->expr);
        }
        if ($target && $stmt instanceof T\Expression && ($key=$this->callbackKey($target))!==null) {
            $fn=$stmt->expr->expr;
            unset($this->callbackOutputs[$key],$this->fixtureReceivers[$key],$this->fixtureReceivers['call:'.$key],$this->fixtureReceivers['held:'.$key]);
            if ($fn instanceof E\Closure || $fn instanceof E\ArrowFunction) $this->fixtureReceivers['call:'.$key]=$fn;
            if ($fn instanceof E\Array_ && count($fn->items)===2 && ($member=$fn->items[1]?->value) instanceof S\String_ &&
                isset($this->referenceMethods()[strtolower($member->value)])) $this->callbackOutputs[$key]=new Identifier($member->value);
            $service=$fn instanceof E\New_ ? $fn->class :
                (called($fn,['app','resolve']) && count($fn->args)===1 && ($fn->args[0]->value ?? null) instanceof E\ClassConstFetch &&
                    $fn->args[0]->value->name instanceof Identifier && (string)$fn->args[0]->value->name==='class' ?
                    $fn->args[0]->value->class : null);
            if ($service instanceof Name) $this->fixtureReceivers[$key]=ltrim($this->name($service,true),'\\');
            if ($fn instanceof E\FuncCall && $fn->name instanceof Name && $fn->name->isUnqualified() &&
                ($this->applicationReturnTypes[(string)$fn->name] ?? null)==='Illuminate\Http\Client\Factory')
                $this->fixtureReceivers[$key]='Illuminate\Http\Client\Factory';
            if ($fn instanceof E\StaticCall && $fn->class instanceof Name && (string)$fn->class==='Closure' &&
                $fn->name instanceof Identifier && (string)$fn->name==='bind') $fn=$fn->args[0]->value ?? null;
            if ($fn instanceof E\Closure && ($outputs=array_filter($fn->params,static fn($p)=>$p->byRef))) {
                $this->callbackOutputs[$key]=$outputs;
                $fn->setAttribute('outputParameters',true);
            }
        }
        $slot = $target instanceof E\ArrayDimFetch && !$target->dim ? $target->var : $target;
        if ($slot instanceof E\ArrayDimFetch && $slot->var instanceof E\Variable && $slot->var->name==='GLOBALS' &&
            $slot->dim instanceof S\String_ && preg_match('/^[a-zA-Z_]\w*Binaries$/D',$slot->dim->value)) {
            $name = $slot->dim->value;
            $local = new E\Variable($name,$slot->getAttributes());
            if (!isset($this->variables[$name])) $this->statement(new T\Global_([$local]));
            must(str_starts_with($this->references[$name] ?? '','_fixture_list_'),$slot,'fixture name collision');
            $stmt = clone $stmt;
            $stmt->expr = clone $stmt->expr;
            if ($stmt instanceof T\Foreach_) $stmt->expr->left = $local;
            elseif ($slot===$target) $stmt->expr->var = $local;
            else {
                $stmt->expr->var = clone $target;
                $stmt->expr->var->var = $local;
            }
        }
        if ($stmt instanceof T\Nop) return;
        if ($mutation = $stmt->getAttribute('boundMutation')) {
            [$instance,$array,$method,$class] = $mutation;
            $updated = $this->invoke('\\Closure::bind(function(array $data) { $this->'.$method.
                '($data); return $data; },$args[0],'.$class.'::class)($args[1])',
                [$this->value($instance),$this->value($array)]);
            $this->assignLocal($array->name,$updated);
            return;
        }
        if ($stmt instanceof T\Global_) {
            foreach ($stmt->vars as $var) {
                must($var instanceof E\Variable && is_string($var->name) &&
                    preg_match('/Binaries$/D',$var->name) && !isset($this->variables[$var->name]),
                    $stmt,'unsupported global');
                // The cleanup registry belongs to one case, never to the PHP worker.
                $this->privateTemp = $this->hasTemporaryFile = $this->usesHelperCells = true;
                $key = 'fixtures_'.hash('sha256',$var->name);
                $cell = '_fixture_list_'.count($this->lines);
                $this->lines[] = "let $cell = app.helper_locals.entry(\"$key\")".
                    '.or_insert_with(|| Shared::new(Array(vec![]))).clone();';
                $this->references[$var->name] = $this->variables[$var->name] = $cell;
            }
            return;
        }
        if ($stmt instanceof T\Expression && ($write=$stmt->expr) instanceof E\Assign) {
            if ($write->var instanceof E\ArrayDimFetch && called($write->var->var,['app']) &&
                !$write->var->var->args && $write->var->dim instanceof S\String_ && $write->var->dim->value==='env') {
                must($write->expr instanceof S\String_ || $write->expr instanceof E\Variable ||
                    ($write->expr instanceof E\PropertyFetch && $write->expr->var instanceof E\Variable &&
                        $write->expr->var->name==='this' && $write->expr->name instanceof Identifier),$write,'test environment label');
                $this->privateTemp = true;
                $this->invoke('FixtureEnvironment::applicationLabel($args[0])',[$this->value($write->expr)]);
                return;
            }
            if ($write->var instanceof E\Variable && in_array($write->var->name,['_SERVER','_ENV'],true)) {
                $this->privateTemp = true;
                $name = $write->var->name;
                $items = $write->expr instanceof E\Array_ ? $write->expr->items : [];
                if (count($items)===2 && ($items[0]->unpack ?? false) && ($items[1]->unpack ?? false) &&
                    $items[1]->value instanceof E\Variable) {
                    $base = $items[0]->value;
                    $last = $items[1]->value;
                    if ($base instanceof E\Variable && $base->name===$name) {
                        $this->invoke('FixtureEnvironment::overlay("'.$name.'",$args[0])',[$this->value($last)]);
                        return;
                    }
                    if (called($base,['array_diff_key'])) {
                        [$bag,$keys] = argsOf($base,2);
                        if ($bag instanceof E\Variable && $bag->name===$name && $keys instanceof E\Variable) {
                            $this->invoke('FixtureEnvironment::overlay("'.$name.'",$args[0],$args[1])',[$this->value($keys),$this->value($last)]);
                            return;
                        }
                    }
                }
                $this->invoke('FixtureEnvironment::restore("'.$write->var->name.'",$args[0])',[$this->value($write->expr)]);
                return;
            }
            if ($write->var instanceof E\ArrayDimFetch && $write->var->var instanceof E\Variable &&
                in_array($write->var->var->name,['_SERVER','_ENV'],true) && $write->var->dim) {
                $key = $this->value($write->var->dim);
                $value = $write->expr;
                if ($value instanceof E\Assign) {
                    $this->statement(new T\Expression($value));
                    $value = $value->expr;
                    must($value instanceof E\Variable,$write,'chained environment assignment');
                }
                $this->privateTemp = true;
                if ($write->var->dim instanceof S\String_ && $write->expr instanceof S\String_) {
                    $this->invoke('FixtureEnvironment::literalFixture("'.$write->var->var->name.'",$args[0],$args[1])',[$key,$this->value($value)]);
                } else {
                    $this->invoke('FixtureEnvironment::set("'.$write->var->var->name.'",$args[0],$args[1])',[$key,$this->value($value)]);
                }
                return;
            }
        }
        if ($stmt instanceof T\Unset_ && count($stmt->vars)===2 &&
            ($stmt->vars[0]->var->name ?? null)==='_ENV' && ($stmt->vars[1]->var->name ?? null)==='_SERVER') {
            foreach ($stmt->vars as $target) {
                must($target instanceof E\ArrayDimFetch && $target->var instanceof E\Variable &&
                    $target->dim instanceof S\String_,$target,'literal fixture unset');
                $this->invoke('FixtureEnvironment::literalFixture("'.$target->var->name.'",$args[0],null)',
                    [$this->value($target->dim)]);
            }
            return;
        }
        if ($stmt instanceof T\Expression && ($op=$stmt->expr) instanceof E\MethodCall &&
            $op->var instanceof E\Variable && $op->var->name==='this' &&
            $op->name instanceof Identifier && (string)$op->name==='addToAssertionCount') {
            [$count] = argsOf($op,1);
            must($count instanceof S\Int_ && $count->value>0,$op,'assertion count');
            $this->recordCheck($count->value);
            return;
        }
        if ($stmt instanceof T\Expression && ($op=$stmt->expr) instanceof E\MethodCall &&
            $op->var instanceof E\Variable && $op->var->name==='this' &&
            $op->name instanceof Identifier && (string)$op->name==='markTestSkipped') {
            $reason = $op->args ? $this->value(argsOf($op,1)[0]) : 'text("")';
            $this->lines[] = 'skip_case('.$reason.')?;';
            return;
        }
        if ($stmt instanceof T\Expression && $stmt->expr instanceof E\Eval_) {
            $this->fixtureDeclaration($stmt->expr);
            return;
        }
        if ($stmt instanceof T\Expression && $stmt->expr instanceof E\AssignOp\Coalesce &&
            ($target=$stmt->expr->var) instanceof E\ArrayDimFetch && $target->var instanceof E\ArrayDimFetch &&
            $target->var->var instanceof E\Variable && $target->var->dim && $target->dim &&
            $stmt->expr->expr instanceof E\Array_ && !$stmt->expr->expr->items) {
            $root=$target->var->var;
            $args=[$this->value($root),$this->value($target->var->dim),$this->value($target->dim)];
            $state=$this->activeArraySlots[$root->name] ?? null;
            $local=$state!==null && !$this->references && $args[0]===$state.'.clone()' &&
                ($this->variables[$root->name] ?? null)===$state && !str_contains($args[1].$args[2],$state);
            if ($local) $args[0]=$state;
            $result=$this->invoke('(static function(array $a,$i,$j){$a[$i][$j] ??= [];return $a;})(...$args)',$args);
            if ($local) {
                $this->appendedSlots[$state]=true;
                $this->lines[]="$state = $result;";
            } else $this->assignLocal($root->name,$result);
            return;
        }
        if ($stmt instanceof T\Expression && $stmt->expr instanceof E\AssignOp\Coalesce &&
            $stmt->expr->var instanceof E\ArrayDimFetch && $stmt->expr->var->var instanceof E\Variable &&
            ($this->simpleKey($stmt->expr->var->dim) || $stmt->expr->var->dim instanceof E\Variable)) {
            $target = $stmt->expr->var;
            $value = new E\BinaryOp\Coalesce($target,$stmt->expr->expr);
            $this->updateArray($target,$value);
            return;
        }
        if ($stmt instanceof T\Expression && $stmt->expr instanceof E\New_) {
            $this->value($stmt->expr);
            return;
        }
        if ($stmt instanceof T\For_ || $stmt instanceof T\Foreach_ || $stmt instanceof T\While_) {
            // A translated suite is there to be read: its loops are of Rust, although each step goes to PHP.
            $copy = $this->prefersRust() ? $this->cloned($stmt) : null;
            $before = $copy && $this->onlyNestedWork($copy) ? $this->state() : null;
            if ($copy && $this->attempt(function () use ($stmt,$owner): true { $this->loop($stmt,$owner); return true; })) {
                // A loop within another multiplies those steps, so it runs whole in PHP when it checks nothing.
                // Not one that needs a process or files of its own: only its steps tell that.
                if ($before && [$this->privateTemp,$this->hasTemporaryFile,$this->fakeDisk,$this->testingLinks]===
                    [$before['privateTemp'],$before['hasTemporaryFile'],$before['fakeDisk'],$before['testingLinks']]) {
                    $rust = $this->state();
                    $this->restore($before);
                    if (!$this->attempt(fn(): bool => $this->nativeLoop($copy) ?: throw new DomainException('nested loop'))) $this->restore($rust);
                }
                return;
            }
            if (!$this->nativeLoop($copy ?? $stmt)) $this->loop($copy ?? $stmt,$owner);
            return;
        }
        if ($stmt instanceof T\Block) {
            if ($this->nativeLoop($stmt)) return;
            foreach ($stmt->stmts as $inner) $this->statement($inner,$owner);
            return;
        }
        if ($stmt instanceof T\Do_) {
            $this->loop($stmt,$owner);
            return;
        }
        if ($stmt instanceof T\TryCatch) {
            $this->tryFinally($stmt,$owner);
            return;
        }
        if ($stmt instanceof T\Unset_) {
            foreach ($stmt->vars as $target) {
                if ($target instanceof E\Variable && is_string($target->name)) {
                    must(!isset($this->references[$target->name]),$target,'unset shared local');
                    // A fixture that restores state in its destructor has to run it here.
                    if (isset($this->variables[$target->name],$this->fixtureReceivers['$'.$target->name])) {
                        $object = $this->localValue($target->name);
                        $captured = isset($this->fixtureReceivers['held:$'.$target->name]) ? 'true' : 'false';
                        // Not while another variable of the test has it. What PHP itself holds goes on there.
                        $others = array_filter(array_keys($this->variables),fn($name) => (string)$name!==$target->name && !str_starts_with($this->variables[$name],'_promoted_'));
                        $others = array_map(fn($name) => $this->localValue((string)$name),array_values($others));
                        if ($others) $this->lines[] = 'if ![&'.implode(', &',$others)."].iter().any(|other| other.has_object(&$object)) {";
                        $this->invoke('Registry::discard($args[0],'.$captured.')',[$object]);
                        if ($others) $this->lines[] = '}';
                    }
                    unset($this->variables[$target->name],$this->fixtureReceivers['$'.$target->name],$this->fixtureReceivers['held:$'.$target->name]);
                } elseif ($target instanceof E\ArrayDimFetch && $target->var instanceof E\Variable &&
                    in_array($target->var->name,['_SERVER','_ENV'],true) && $target->dim) {
                    $this->invoke('FixtureEnvironment::set("'.$target->var->name.'",$args[0],null)',[$this->value($target->dim)]);
                } elseif ($target instanceof E\ArrayDimFetch) $this->updateArray($target,null);
                elseif ($target instanceof E\PropertyFetch && $target->name instanceof Identifier && $target->var instanceof E\Variable &&
                    $target->var->name!=='this')
                    $this->invoke('(static function($o){unset($o->'.$target->name.');})($args[0])',[$this->value($target->var)]);
                else throw new DomainException('unsupported unset target');
            }
            return;
        }
        if ($stmt instanceof T\If_) {
            // The assignment in if (($item = read()) !== false) belongs to
            // the enclosing scope, even when the comparison is false.
            if (($stmt->cond instanceof E\BinaryOp\NotIdentical || $stmt->cond instanceof E\BinaryOp\Identical) &&
                $stmt->cond->left instanceof E\Assign && $stmt->cond->left->var instanceof E\Variable) {
                $this->statement(new T\Expression($stmt->cond->left),$owner);
                $stmt=clone $stmt;
                $stmt->cond=clone $stmt->cond;
                $stmt->cond->left=$stmt->cond->left->var;
            }
            if ($stmt->cond instanceof E\Assign && $stmt->cond->var instanceof E\Variable) {
                // A leading if condition always runs. Its binding must outlive
                // the condition block, including the false branch.
                $this->statement(new T\Expression($stmt->cond),$owner);
                $stmt = clone $stmt;
                $stmt->cond = $stmt->cond->var;
            }
            if ($stmt->cond instanceof E\BooleanNot && called($stmt->cond->expr,['preg_match','preg_match_all']) &&
                count($stmt->cond->expr->args)>=3) {
                $stmt = clone $stmt;
                $stmt->cond = new E\BooleanNot(new E\Variable('matchCount',[
                    'rustReceiver'=>$this->captureMatches($stmt->cond->expr)]));
            }
            if (called($stmt->cond,['preg_match','preg_match_all']) && count($stmt->cond->args)>=3) {
                $stmt = clone $stmt;
                $stmt->cond = new E\Variable('matchCount',['rustReceiver'=>$this->captureMatches($stmt->cond)]);
            }
            // `preg_match($pattern,$text,$found) !== 1`: what it finds is of use after the branch too.
            if ($stmt->cond instanceof E\BinaryOp && called($stmt->cond->left,['preg_match','preg_match_all']) && count($stmt->cond->left->args)>=3 &&
                in_array($stmt->cond->getOperatorSigil(),['===','!==','==','!=','>','>=','<','<='],true)) {
                $stmt = clone $stmt;
                $stmt->cond = clone $stmt->cond;
                $stmt->cond->left = new E\Variable('matchCount',['rustReceiver'=>$this->captureMatches($stmt->cond->left)]);
            }
            if (!$owner || !$this->returnGuard($owner,$stmt)) $this->branch($stmt,$owner);
            return;
        }
        if ($stmt instanceof T\Echo_ && $owner instanceof E\Closure && count($stmt->exprs)===1 &&
            called($stmt->exprs[0],['str_repeat'])) {
            $this->invoke('(static function($text){echo $text;})($args[0])',[$this->value($stmt->exprs[0])]);
            return;
        }
        if ($stmt instanceof T\Static_ && $stmt->getAttribute('literalList')) {
            $this->assignLocal($stmt->vars[0]->var->name,$this->value($stmt->vars[0]->default));
            return;
        }
        must($stmt instanceof T\Expression,$stmt,'non-expression statement');
        $x = $stmt->expr;
        // exists() || create(), as a statement.
        if ($x instanceof E\BinaryOp\BooleanOr || $x instanceof E\BinaryOp\LogicalOr || $x instanceof E\BinaryOp\BooleanAnd || $x instanceof E\BinaryOp\LogicalAnd) {
            $isOr = $x instanceof E\BinaryOp\BooleanOr || $x instanceof E\BinaryOp\LogicalOr;
            $this->statement(new T\If_($isOr ? new E\BooleanNot($x->left) : $x->left,['stmts'=>[new T\Expression($x->right,$x->right->getAttributes())]],$stmt->getAttributes()),$owner);
            return;
        }
        if ($x instanceof E\Match_) {
            if (array_filter($x->arms,static fn($arm)=>$arm->body instanceof E\Assign)) {
                $this->matchStatement($x,$owner);
                return;
            }
            $this->selection($x,true);
            return;
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier &&
            (string)$x->name==='markTestSkipped' && (($x->var instanceof E\Variable && $x->var->name==='this') ||
            (called($x->var,['test']) && !$x->var->args))) {
            $this->skipCase($x->args ? argsOf($x,1)[0] : null);
            return;
        }
        if (called($x,['exec']) && count($x->args)===1 && called($x->args[0]->value ?? null,['sprintf'])) {
            [$format,$page,$out,$in] = argsOf($x->args[0]->value,4);
            must($this->hasTemporaryFile && $format instanceof S\String_ &&
                $format->value==='gs -q -dNOPAUSE -dBATCH -dSAFER -sDEVICE=pnggray -r72 -dFirstPage=%1$d -dLastPage=%1$d -sOutputFile=%2$s %3$s 2>/dev/null' &&
                called($out,['escapeshellarg']) && called($in,['escapeshellarg']),$x,'expected PDF page render');
            $this->invoke('TemporaryFiles::renderPage(...$args)',[$this->value($page),
                $this->value(argsOf($out,1)[0]),$this->value(argsOf($in,1)[0])]);
            return;
        }
        if ($this->preserveInactive && called($x,['exec']) && count($x->args)===3) {
            [$cmd,$output,$status] = argsOf($x,3);
            $probe = $cmd instanceof S\String_ ? match ($cmd->value) {
                'command -v gs 2>/dev/null' => 'pdfToolStatus("gs")',
                'command -v pdftk 2>/dev/null' => 'pdfToolStatus("pdftk")',
                'command -v pdftk 2>/dev/null && command -v gs 2>/dev/null' =>
                    '(pdfToolStatus("pdftk") ?: pdfToolStatus("gs"))',
                default => null,
            } : null;
            must($probe!==null &&
                $output instanceof E\Variable && $status instanceof E\Variable && is_string($output->name) &&
                is_string($status->name) && !isset($this->variables[$output->name]) &&
                !isset($this->references[$output->name]) && $status->name!==$output->name,$x,'unsupported command');
            // No shell command. Only the probe status is available to the helper.
            $this->assignLocal($status->name,$this->invoke($probe,[]));
            return;
        }
        if (called($x,['sleep'])) {
            [$seconds] = argsOf($x,1);
            must($seconds instanceof S\Int_ && $seconds->value>=0 && $seconds->value<=2,$x,'bounded delay required');
            $this->lines[] = 'std::thread::sleep(std::time::Duration::from_secs('.$seconds->value.'));';
            return;
        }
        if (called($x,['usleep'])) {
            [$micros] = argsOf($x,1);
            must($micros instanceof S\Int_ && $micros->value>=0 && $micros->value<=2_000_000,$x,'bounded delay required');
            $this->lines[] = 'std::thread::sleep(std::time::Duration::from_micros('.$micros->value.'));';
            return;
        }
        if ($x instanceof E\Ternary && $x->if) {
            $arm = static fn(E $value) => $value instanceof E\ConstFetch && strtolower((string)$value->name)==='null'
                ? [] : [new T\Expression($value)];
            $this->statement(new T\If_($x->cond,[
                'stmts'=>$arm($x->if), 'else'=>new T\Else_($arm($x->else)),
            ]),$owner);
            return;
        }
        if ($x instanceof E\Throw_ || ($x instanceof E\ErrorSuppress && called($x->expr,['unlink','rmdir','mkdir']))) {
            $this->value($x);
            return;
        }
        if (called($x,['preg_match','preg_match_all']) && count($x->args)>=3) {
            $this->captureMatches($x);
            return;
        }
        if (called($x,['sort','rsort','ksort','krsort','asort','arsort'])) {
            must(in_array(count($x->args),[1,2],true),$x,'sort signature');
            $args = argsOf($x,count($x->args));
            $array = $args[0];
            if ($array instanceof E\PropertyFetch && $array->name instanceof Identifier) {
                $values = [$this->value($array->var)];
                if (isset($args[1])) $values[] = $this->value($args[1]);
                $this->invoke('\\'.$x->name.'($args[0]->'.$array->name.',$args[1] ?? SORT_REGULAR)',$values);
                return;
            }
            must($array instanceof E\Variable && is_string($array->name),$x,'local sort target');
            $values = [$this->value($array)];
            if (isset($args[1])) $values[] = $this->value($args[1]);
            $sorted = $this->invoke('(static function($args) { \\'.$x->name.
                '($args[0],$args[1] ?? SORT_REGULAR); return $args[0]; })($args)',$values);
            $this->assignLocal($array->name,$sorted);
            return;
        }
        if (called($x,['libxml_set_external_entity_loader'])) {
            [$loader] = argsOf($x,1);
            must($loader instanceof E\ConstFetch && strtolower((string)$loader->name)==='null',
                $x,'only resetting the XML loader is supported');
            $this->invoke('\\libxml_set_external_entity_loader(null)',[]);
            return;
        }
        if (called($x,['data_set'])) {
            $args = argsOf($x,count($x->args)===4 ? 4 : 3);
            $target = $args[0];
            must($target instanceof E\Variable && is_string($target->name) && $target->name!=='this',
                $x,'local data_set target');
            $values = [];
            foreach ($args as $arg) $values[] = $this->value($arg);
            $updated = $this->invoke('(static function($args) { \\data_set(...$args); return $args[0]; })($args)',$values);
            $this->assignLocal($target->name,$updated);
            return;
        }
        if (called($x,['dump']) && !isset($this->helpers['dump'])) {
            [$message] = argsOf($x,1);
            $text = $this->value($message);
            $this->lines[] = 'if let Text(bytes) = '.$text.' { eprintln!("{}", String::from_utf8_lossy(&bytes)); } else { return Err("expected text diagnostic".into()); }';
            return;
        }
        if (called($x,['assert'])) {
            $args = argsOf($x,count($x->args)===2 ? 2 : 1);
            if (isset($args[1])) lit($args[1]);
            [$condition] = $args;
            $guard = $this->value($condition);
            $this->lines[] = 'assert!(('.$guard.').truthy(), "assert at PHP line '.$x->getStartLine().'");';
            return;
        }
        if (called($x,['parse_str'])) {
            [$query,$output] = argsOf($x,2);
            must($output instanceof E\Variable && is_string($output->name),$x,'parse_str target');
            $this->assignLocal($output->name,$this->invoke('queryParams($args[0])',[$this->value($query)]));
            return;
        }
        // Environment snapshots stay inside the dedicated PHP process.
        if ($x instanceof E\Assign && $x->expr instanceof E\Assign &&
            $x->expr->var instanceof E\Variable && is_string($x->expr->var->name) &&
            ($x->var instanceof E\Variable ||
                ($x->var instanceof E\PropertyFetch && $x->var->var instanceof E\Variable && $x->var->name instanceof Identifier) ||
                ($x->var instanceof E\ArrayDimFetch && !$x->var->dim))) {
            $this->statement(new T\Expression($x->expr),$owner);
            $x = clone $x;
            $x->expr = $x->expr->var;
        }
        if ($x instanceof E\Assign && $x->var instanceof E\List_) {
            $this->unpackList($x->var,$this->value($x->expr));
            return;
        }
        if ($x instanceof E\Assign && $x->var instanceof E\Variable && is_string($x->var->name)) {
            // PHP creates the self-reference before assigning the closure.
            $name = $x->var->name;
            if ($x->expr instanceof E\Closure && !isset($this->variables[$name]) && isset($this->references[$name])) {
                foreach ($x->expr->uses as $use) {
                    if ($use->byRef && $use->var->name===$name) $this->variables[$name] = $this->references[$name];
                }
            }
            $this->markLazy($x->expr);
            $rhs = called($x->expr,['preg_match','preg_match_all']) && count($x->expr->args)>=3
                ? $this->captureMatches($x->expr) : $this->value($x->expr);
            $var = '_local_'.count($this->lines);
            $this->lines[] = "let $var = $rhs;";
            $this->assignLocal($x->var->name,$var);
            // Tie the class to this immutable binding, never to a shared cell or a later assignment.
            if (!isset($this->references[$name]) && ($class=$this->factoryOwner($x->expr)))
                $this->fixtureReceivers['factory:$'.$name.':'.$var]=$class;
            return;
        }
        if (($x instanceof E\PostInc || $x instanceof E\PreInc || $x instanceof E\PostDec || $x instanceof E\PreDec) &&
            $x->var instanceof E\ArrayDimFetch && $x->var->var instanceof E\Variable &&
            is_string($x->var->var->name) && $x->var->dim) {
            $op = $x instanceof E\PostInc || $x instanceof E\PreInc ? '++' : '--';
            $key = $this->value($x->var->dim);
            $items = $this->value($x->var->var);
            $updated = $this->invoke('(static function(array $items,$key) { '.$op.'$items[$key]; return $items; })($args[0],$args[1])',[$items,$key]);
            $this->assignLocal($x->var->var->name,$updated);
            return;
        }
        if ($x instanceof E\Assign && $x->var instanceof E\StaticPropertyFetch &&
            $x->var->class instanceof E\Variable && $x->var->name instanceof PhpParser\Node\VarLikeIdentifier) {
            $this->invoke('($args[0]::$'.$x->var->name.' = $args[1])',[$this->value($x->var->class),$this->value($x->expr)]);
            return;
        }
        if ($x instanceof E\Assign && ($x->var instanceof E\StaticPropertyFetch ||
            ($x->var instanceof E\ArrayDimFetch && $x->var->var instanceof E\StaticPropertyFetch))) {
            $target = $x->var;
            $values = [];
            $suffix = '';
            if ($target instanceof E\ArrayDimFetch) {
                if ($target->dim) $values[] = $this->value($target->dim);
                $suffix = $target->dim ? '[$args[0]]' : '[]';
                $target = $target->var;
            }
            $symbol = $this->doubleProperty($target).$suffix.' = $args['.count($values).']';
            $values[] = $this->value($x->expr);
            $this->invoke('('.$symbol.')',$values);
            return;
        }
        if ($x instanceof E\Assign && $x->var instanceof E\ArrayDimFetch) {
            $this->updateArray($x->var,$x->expr);
            return;
        }
        if (($x instanceof E\PostInc || $x instanceof E\PreInc || $x instanceof E\PostDec || $x instanceof E\PreDec) &&
            $x->var instanceof E\Variable && is_string($x->var->name)) {
            $op = $x instanceof E\PostInc || $x instanceof E\PreInc ? '++' : '--';
            if (str_starts_with($this->variables[$x->var->name] ?? '','_promoted_')) {
                $this->value($x);
                return;
            }
            $value = $this->value($x->var);
            $this->assignLocal($x->var->name,$this->invoke('('.$op.'$args[0])',[$value]));
            return;
        }
        if ($x instanceof E\AssignOp\Concat && $x->var instanceof E\PropertyFetch && $x->var->name instanceof Identifier &&
            $x->var->var instanceof E\Variable) {
            $this->invoke('$args[0]->'.$x->var->name.' .= $args[1]',[$this->value($x->var->var),$this->value($x->expr)]);
            return;
        }
        if ($x instanceof E\BinaryOp\Coalesce) {
            $this->value($x);
            return;
        }
        if (($x instanceof E\AssignOp\Minus || $x instanceof E\AssignOp\Plus) && $x->var instanceof E\ArrayDimFetch) {
            if ($x->var->var instanceof E\Variable && $x->var->dim) {
                $name=$x->var->var->name;
                $key=$x->var->dim;
                // PHP reads a simple index variable when applying the update, after the RHS.
                $late=$key instanceof E\Variable && $this->writesTo($key,$x->expr);
                if (!$late) $index=$this->value($key);
                $rhs=$this->value($x->expr);
                $local=$this->invoke('(static function($a,$k,$v){$a[$k] '.($x instanceof E\AssignOp\Minus?'-=':'+=').' $v;return $a;})(...$args)',
                    [$this->value($x->var->var),$late ? $this->value($key) : $index,$rhs]);
                $this->assignLocal($name,$local);
                return;
            }
            $root=$x->var;
            while ($root instanceof E\ArrayDimFetch) {
                must($root->dim instanceof S\String_ || $root->dim instanceof S\Int_,$root,'constant compound key');
                $root=$root->var;
            }
            must($root instanceof E\Variable,$root,'local compound target');
            $op=$x instanceof E\AssignOp\Minus ? E\BinaryOp\Minus::class : E\BinaryOp\Plus::class;
            $this->updateArray($x->var,new $op($x->var,$x->expr));
            return;
        }
        if ($x instanceof E\AssignOp && $x->var instanceof E\Variable && is_string($x->var->name)) {
            $op = match (true) {
                $x instanceof E\AssignOp\Coalesce => E\BinaryOp\Coalesce::class,
                $x instanceof E\AssignOp\Concat => E\BinaryOp\Concat::class,
                $x instanceof E\AssignOp\Plus => E\BinaryOp\Plus::class,
                $x instanceof E\AssignOp\Minus => E\BinaryOp\Minus::class,
                default => null,
            };
            must($op,$x,'unsupported compound assignment');
            $rhs = $this->value(new $op($x->var,$x->expr));
            $local = '_local_'.count($this->lines);
            $this->lines[] = "let $local = $rhs;";
            $this->assignLocal($x->var->name,$local);
            return;
        }
        if (($x instanceof E\PostInc || $x instanceof E\PreInc || $x instanceof E\PostDec || $x instanceof E\PreDec) &&
            $x->var instanceof E\PropertyFetch && $x->var->name instanceof Identifier) {
            $op = $x instanceof E\PostInc || $x instanceof E\PreInc ? '++' : '--';
            $this->invoke('(static function($object) { '.$op.'$object->'.$x->var->name.'; })($args[0])',
                [$this->value($x->var->var)]);
            return;
        }
        if ($x instanceof E\Assign && $x->var instanceof E\PropertyFetch &&
            ($x->var->name instanceof E\Variable || ($x->var->name instanceof E\BinaryOp\Concat &&
                $x->var->name->left instanceof E\Variable && $x->var->name->right instanceof S\String_))) {
            $this->invoke('($args[0]->{$args[1]} = $args[2])',
                [$this->value($x->var->var),$this->value($x->var->name),$this->value($x->expr)]);
            return;
        }
        if ($x instanceof E\Assign && $x->var instanceof E\PropertyFetch && $x->var->name instanceof Identifier) {
            $object = $this->value($x->var->var);
            $val = $this->value($x->expr);
            $this->invoke('($args[0]->'.$x->var->name.' = $args[1])',[$object,$val]);
            return;
        }
        if ($x instanceof E\Include_ && $x->type===E\Include_::TYPE_REQUIRE && called($x->expr,['base_path'])) {
            [$file] = argsOf($x->expr,1);
            must($file instanceof S\String_ && preg_match('~^routes/[a-zA-Z0-9_-]+[.]php$~D',$file->value),
                $x,'literal route filename');
            $this->invoke('(static function () { require \\base_path('.var_export($file->value,true).'); })()',[]);
            return;
        }
        if ($x instanceof E\Assign && $x->var instanceof E\Variable) throw new DomainException('dynamic assignment');
        // Test helpers often import PHPUnit's Assert under a local alias.
        // Share the same explicit assertion list as test-case methods.
        if ($x instanceof E\StaticCall && $x->class instanceof Name && $x->name instanceof Identifier &&
            (str_starts_with((string)$x->name,'assert') || (string)$x->name==='fail') &&
            $this->name($x->class,true)==='\\PHPUnit\\Framework\\Assert') {
            $x = new E\MethodCall(new E\FuncCall(new Name('test')),$x->name,$x->args,$x->getAttributes());
        }
        if ($x instanceof E\StaticCall && $x->class instanceof Name && $x->name instanceof Identifier &&
            str_starts_with((string)$x->name,'assert')) {
            $symbol = $this->name($x->class).'::'.$x->name;
            if (isset($this->architectureChecks[$symbol])) $this->architectureCheck($x,$symbol);
            elseif ($this->staticAssertion($x)) return;
            elseif (str_starts_with($symbol,'\\App\\') || $this->browser?->portable && self::isKept(ltrim($symbol,'\\').'@'.ltrim($this->name($x->class),'\\'),$this->name($x->class))) $this->value($x);
            else $this->fakeCheck($x);
            return;
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier &&
            $x->var instanceof E\Variable && $x->var->name==='this' &&
            isset($this->activeTraitMethods[(string)$x->name])) {
            $this->traitCall($x,(string)$x->name);
            return;
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier &&
            (($x->var instanceof E\Variable && $x->var->name==='this') || (called($x->var,['test']) && !$x->var->args)) &&
            in_array((string)$x->name,['assertObjectHasProperty','assertSameSize','assertSame','assertNotSame','assertEquals','assertNotEquals',
                'fail','assertTrue','assertFalse','assertNull','assertNotNull','assertCount','assertContains','assertNotContains',
                'assertArrayHasKey','assertArrayNotHasKey','assertStringContainsString','assertStringNotContainsString',
                'assertMatchesRegularExpression','assertDoesNotMatchRegularExpression',
                'assertStringStartsWith','assertStringEndsWith','assertInstanceOf','assertNotInstanceOf',
                'assertEmpty','assertNotEmpty',
                'assertGreaterThan','assertGreaterThanOrEqual','assertLessThan','assertLessThanOrEqual'],true)) {
            $method = (string)$x->name;
            if (in_array($method,['assertMatchesRegularExpression','assertDoesNotMatchRegularExpression'],true)) {
                // Evaluate the pattern first and keep diagnostics in the Rust assertion.
                $args = argsOf($x,count($x->args)===3 ? 3 : 2);
                $pattern = $this->value($args[0]);
                $subject = $this->value($args[1]);
                $detail = $this->assertionDetail($x,$method,$args[2] ?? null);
                $matches = $this->invoke('regexMatches($args[1],$args[0])',[$pattern,$subject]);
                $want = $method==='assertMatchesRegularExpression' ? 'true' : 'false';
                $this->lines[] = 'assert_eq!('.$matches.', Bool('.$want.'), '.$detail.');';
                $this->recordCheck();
                return;
            }
            if ((string)$x->name==='fail') $this->explicitFailures++;
            $this->call('\\PHPUnit\\Framework\\Assert::'.$x->name,$x);
            $this->recordCheck();
            ++$this->phpChecks;
            return;
        }
        if ($this->browserPage && $this->ownCheck($x)) {
            $this->pageHelper($x);
            return;
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier && $this->traitAssertion($x)) return;
        if ($this->browserPage && $x instanceof E\MethodCall && $x->name instanceof Identifier) {
            if (in_array((string)$x->name,self::PAGE_CHECKS,true) && !($x->var instanceof E\Variable && $x->var->name==='this')) {
                $this->value($x);
                return;
            }
            if ($x->var instanceof E\Variable && $x->var->name==='this' &&
                in_array((string)$x->name,projectNames('page_checks'),true)) {
                $this->context=true;
                $this->call('BrowserPage::helper('.var_export((string)$x->name,true).')',$x);
                $this->recordCheck();
                return;
            }
            if ((string)$x->name==='call' && ($factory=$x->var) instanceof E\StaticCall &&
                $factory->name instanceof Identifier && $factory->class instanceof Name && !$factory->args &&
                isset($this->browserSources[$class=ltrim($this->name($factory->class,true),'\\')])) {
                [$receiver]=argsOf($x,1);
                [$hash,$definition,$imports,$strict]=$this->browserSources[$class];
                $method=$definition->getMethod((string)$factory->name);
                must($receiver instanceof E\Variable && $receiver->name==='this' && $method && $method->isStatic() &&
                    $method->isPublic() && !$method->params && count($method->stmts ?? [])===1 &&
                    $method->stmts[0] instanceof T\Return_ && ($fn=$method->stmts[0]->expr) instanceof E\Closure &&
                    !$fn->params && !$fn->uses && !$fn->static && !$fn->byRef && pestVoid($fn) &&
                    ($start=$fn->stmts[0]->expr ?? null) instanceof E\Assign && $start->var instanceof E\Variable &&
                    $start->expr instanceof E\Variable && $start->expr->name==='this',$x,'bound browser scenario');
                $this->sourceHashes[$class]=$hash;
                $visitor=new class($start->var->name) extends PhpParser\NodeVisitorAbstract {
                    public function __construct(private string $alias) {}
                    public function enterNode(PhpParser\Node $n) {
                        if ($n instanceof E\Variable && $n->name===$this->alias) return new E\Variable('this');
                        return null;
                    }
                };
                $body=(new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,$visitor))->traverse(array_slice($fn->stmts,1));
                $saved=[$this->variables,$this->references,$this->imports,$this->strict];
                $this->variables=[];
                $this->imports=$imports;
                $this->strict=$strict;
                try {
                    $this->prepareReferences($body);
                    foreach ($this->testStatements($body) as $line) $this->statement($line);
                } finally { [$this->variables,$this->references,$this->imports,$this->strict]=$saved; }
                return;
            }
        }
        if ($x instanceof E\FuncCall && $x->name instanceof Name && $x->name->isUnqualified() &&
            isset($this->assertionHelpers[(string)$x->name])) {
            // Only count an assertion actually performed by the helper. Checks
            // made in a hook or an earlier helper do not qualify.
            $before = $this->invoke('\PHPUnit\Framework\Assert::getCount()',[]);
            $this->value($x);
            $after = $this->invoke('\PHPUnit\Framework\Assert::getCount()',[]);
            $this->lines[] = 'if '.$after.'.check("toBeGreaterThan", &'.$before.')? {';
            $this->recordCheck();
            $this->lines[] = '}';
            return;
        }
        // A helper can return a dedicated HTTP factory with its own history.
        // Query that instance, never the default facade or the browser server.
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier &&
            in_array((string)$x->name,['assertSentCount','assertNothingSent','assertSent','assertSentInOrder'],true) &&
            !$this->otherProcess() && ($key=$this->callbackKey($x->var))!==null &&
            ($this->fixtureReceivers[$key] ?? null)==='Illuminate\Http\Client\Factory') {
            must(!$x->isFirstClassCallable(),$x,'HTTP assertion callable');
            $this->call('(static fn(\Illuminate\Http\Client\Factory $client)=>$client)($args[0])->'.$x->name,$x,[$this->value($x->var)]);
            $this->recordCheck();
            return;
        }
        if ($this->discardedDispatch($x)) return;
        // A discarded Laravel PendingCommand runs at the end of the PHP
        // statement. The bridge otherwise retains it until after expectException.
        if ($this->pendingArtisan($x)) {
            $this->invoke('$args[0] instanceof \Illuminate\Testing\PendingCommand ? $args[0]->run() : $args[0]',
                [$this->value($x)]);
            return;
        }
        if ($this->fakeCounterCheck($x) || $this->databaseCheck($x) || $this->commandCheck($x)) return;
        // An assertion of the test case, of its traits or of PHPUnit. It throws when it fails.
        if ($this->testingApi && $x instanceof E\MethodCall && $x->name instanceof Identifier && self::isTestCase($x->var) &&
            str_starts_with((string)$x->name,'assert') && !$x->isFirstClassCallable()) {
            $this->context = true;
            $before = $this->invoke('contextAssertions()',[]);
            $this->call('context()->'.$x->name,$x);
            $after = $this->invoke('contextAssertions()',[]);
            $this->lines[] = 'if '.$after.'.check("toBeGreaterThan", &'.$before.')? {';
            $this->recordCheck();
            $this->lines[] = '}';
            return;
        }
        if ($this->responseChecks($x)) return;
        $base = $x;
        while ($base instanceof E\MethodCall || $base instanceof E\PropertyFetch) $base = $base->var;
        if (!called($base,['expect']) && ($x instanceof E\MethodCall || $x instanceof E\NullsafeMethodCall || $x instanceof E\StaticCall || $x instanceof E\FuncCall)) {
            $this->value($x);
            return;
        }
        if ($x instanceof E\PropertyFetch && $x->var instanceof E\PropertyFetch &&
            $x->var->var instanceof E\Variable && $x->name instanceof Identifier && $x->var->name instanceof Identifier) {
            // Accessors and lazy-loaded relations can have observable side effects.
            $this->value($x);
            return;
        }
        $chain = [];
        while ($x instanceof E\MethodCall || $x instanceof E\PropertyFetch) {
            if ($x instanceof E\PropertyFetch && $x->name instanceof S\Int_) {
                $x = clone $x;
                $x->name = new Identifier((string)$x->name->value);
            }
            must($x->name instanceof Identifier,$x,'dynamic expectation');
            $chainItem=$x instanceof E\MethodCall && (string)$x->name==='not' && !$x->args ?
                new E\PropertyFetch($x->var,'not',$x->getAttributes()) : $x;
            array_unshift($chain,$chainItem);
            $x = $x->var;
        }
        must(called($x,['expect']) && $chain,$x,'expected assertion');
        if (count($x->args)===2) {
            // PHP evaluates the extra diagnostic argument to expect even
            // when the global function accepts only the subject.
            [$subject,$diagnostic] = argsOf($x,2);
            must($diagnostic instanceof S\String_ || $diagnostic instanceof S\InterpolatedString ||
                $diagnostic instanceof E\BinaryOp\Concat,$diagnostic,'expected diagnostic string');
            $local = '_observed_'.count($this->lines);
            $expr = $this->value($subject);
            $this->lines[] = "let $local = $expr;";
            $note = $this->value($diagnostic);
            $this->lines[] = "let _ = $note;";
            $subject = new E\Variable('subject',['rustReceiver'=>$local]);
        } else [$subject] = argsOf($x,1);
        $negated = $pendingProperty = false;
        $literalSubject = null;
        $actual = $root = null;
        $consumed = -1;
        foreach ($chain as $index=>$call) {
            if ($index<=$consumed) continue;
            $method = (string)$call->name;
            if ($call instanceof E\MethodCall && $method==='each' && !$negated && $actual!=='exception') {
                if ($actual===null) {
                    $expr = $this->value($subject);
                    $actual = $root = 'actual_'.$this->subjects++;
                    $this->lines[] = "let $actual = $expr;";
                }
                [$fn] = argsOf($call,1);
                must($fn instanceof E\ArrowFunction && count($fn->params)===1 && !$fn->byRef &&
                    !$fn->params[0]->byRef && !$fn->params[0]->variadic,$call,'each callback');
                $inner = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor))->traverse([$fn->expr])[0];
                $cursor = $inner;
                while ($cursor instanceof E\MethodCall || $cursor instanceof E\PropertyFetch) {
                    $last = $cursor;
                    $cursor = $cursor->var;
                }
                must(isset($last) && $cursor instanceof E\Variable && $cursor->name===$fn->params[0]->var->name,$fn,'each receiver');
                $item = new E\Variable('@each');
                $last->var = new E\FuncCall(new Name('expect'),[new PhpParser\Node\Arg($item)]);
                $rows = new E\Variable('rows',['rustReceiver'=>$actual.'.clone()']);
                $this->eachArray(new T\Foreach_($rows,$item,['stmts'=>[new T\Expression($inner)]]),$owner);
                continue;
            }
            if ($root===null && !$negated && $call instanceof E\MethodCall && !$call->args &&
                $method==='getAttributes' && ($chain[$index+1] ?? null) instanceof E\PropertyFetch) {
                $expr = $this->value($subject);
                $root = 'actual_'.$this->subjects++;
                $this->lines[] = "let $root = $expr;";
            }
            if ($call instanceof E\MethodCall && $root && !$negated && !$pendingProperty &&
                !$call->args && ($chain[$index+1] ?? null) instanceof E\PropertyFetch &&
                !preg_match('/^(to|assert|expect|should|__|and$|each$)/',$method) &&
                !in_array((string)$chain[$index+1]->name,['not','each'],true)) {
                $actual = $this->invoke('$args[0]->'.$method.'()',[$root.'.clone()']);
                $pendingProperty = true;
                continue;
            }
            if ($call instanceof E\PropertyFetch && $method==='each') {
                must(!$negated && $actual!=='exception',$call,'unsupported each subject');
                $collection = $actual===null ? $subject : new E\Variable('collection',['rustReceiver'=>$actual.'.clone()']);
                $item = new E\Variable('@each');
                $expect = new E\FuncCall(new Name('expect'),[new PhpParser\Node\Arg($item)]);
                $statements = [];
                $opposite = false;
                foreach (array_slice($chain,$index+1,null,true) as $position=>$step) {
                    if ($step instanceof E\MethodCall && (string)$step->name==='and') break;
                    $consumed = $position;
                    if ($step instanceof E\PropertyFetch && (string)$step->name==='not' && !$opposite) {
                        $opposite = true;
                        continue;
                    }
                    must($step instanceof E\MethodCall && (string)$step->name!=='and',$step,'unsupported each chain');
                    argsOf($step,count($step->args));
                    $inner = clone $step;
                    $inner->var = $opposite ? new E\PropertyFetch($expect,'not') : $expect;
                    $statements[] = new T\Expression($inner);
                    $opposite = false;
                }
                must($statements && !$opposite,$call,'incomplete each chain');
                // Pest finishes a check on the whole collection before starting
                // the next. Evaluate the original subject exactly once.
                $value = $this->value($collection);
                $local = '_each_'.count($this->lines);
                $this->lines[] = "let $local = $value;";
                foreach ($statements as $statement) {
                    foreach ($statement->expr->args as $i=>$arg) {
                        if ($this->constantValue($arg->value)) continue;
                        // Evaluate scalar arguments once per assertion, even for an empty collection.
                        $argValue = $this->value($arg->value);
                        $binding = '_each_argument_'.count($this->lines);
                        $this->lines[] = "let $binding = $argValue;";
                        $statement->expr->args[$i] = new PhpParser\Node\Arg(
                            new E\Variable('argument',['rustReceiver'=>$binding.'.clone()']));
                    }
                    $rows = new E\Variable('rows',['rustReceiver'=>$local.'.clone()']);
                    $this->eachArray(new T\Foreach_($rows,$item,['stmts'=>[$statement]]),$owner);
                }
                $root = $actual = $local;
                $pendingProperty = false;
                continue;
            }
            if ($call instanceof E\PropertyFetch) {
                must(!$negated,$call,'unsupported property');
                if ($method==='not') {
                    $negated = true;
                    continue;
                }
                must(($method!=='value' || $pendingProperty) && !preg_match('/^(to[A-Z]|__)/',$method) && !in_array($method,[
                    'each','and','json','dump','dd','ddWhen','ddUnless','ray','sequence',
                    'match','when','unless','any','opposite','expectation','original',
                ],true) && $actual!=='exception',$call,'unsupported property');
                if ($root===null) {
                    $expr = $this->value($subject);
                    $root = 'actual_'.$this->subjects++;
                    $this->lines[] = "let $root = $expr;";
                }
                // A new path after an assertion starts at the original subject.
                $source = $pendingProperty ? $actual : $root;
                $actual = $this->invoke('(is_array($args[0]) ? ($args[0]["'.$method.'"] ?? null) : ($args[0]->{"'.$method.'"} ?? null))',
                    [$source.'.clone()']);
                $pendingProperty = true;
                continue;
            }
            if ($method === 'and') {
                if ($actual===null && $subject instanceof E\Variable && !$pendingProperty && !$negated)
                    $actual=$this->value($subject);
                must(!$pendingProperty && !$negated && $actual !== null,$call,'invalid chain');
                [$subject] = argsOf($call,1);
                $actual = $root = null;
                continue;
            }
            $pendingProperty = false;
            if ($method === 'toThrow' && $actual === null) {
                if ($subject instanceof E\FuncCall && $subject->name instanceof Name &&
                    ($factory=$this->helpers[(string)$subject->name][0] ?? null) &&
                    $factory->returnType instanceof Name && $this->name($factory->returnType,true)==='\\Closure') {
                    // Creating the callback can itself fail. Only invoking it
                    // belongs inside the expected-exception boundary.
                    $value = $this->value($subject);
                    $local = '_exception_callback_'.count($this->lines);
                    $this->lines[] = "let $local = $value;";
                    $subject = new E\Variable('@'.$local);
                    $this->variables[$subject->name] = $local;
                }
                if ($subject instanceof E\Variable || $subject instanceof E\PropertyFetch) {
                    $subject = new E\ArrowFunction(['expr'=>new E\FuncCall($subject)]);
                }
                must(($subject instanceof E\ArrowFunction || $subject instanceof E\Closure) && !$subject->params && !$subject->attrGroups &&
                    !$subject->byRef && ($subject instanceof E\ArrowFunction || !$subject->returnType || ($subject->returnType instanceof Identifier && in_array((string)$subject->returnType,['mixed','void'],true))) &&
                    ($subject instanceof E\Closure || $subject->expr instanceof E\MethodCall ||
                        $subject->expr instanceof E\NullsafeMethodCall || $subject->expr instanceof E\PropertyFetch || $subject->expr instanceof E\Match_ || $subject->expr instanceof E\Ternary ||
                        $subject->expr instanceof E\Array_ || $subject->expr instanceof E\Throw_ || $subject->expr instanceof E\StaticCall || $subject->expr instanceof E\New_ || $subject->expr instanceof E\FuncCall),
                    $subject,'unsupported exception callback');
                $inspect = null;
                $first = $call->args[0]->value ?? null;
                if (!$negated && ($first instanceof E\Closure || $first instanceof E\ArrowFunction)) {
                    [$handler] = argsOf($call,1);
                    must(count($handler->params)===1 && $handler->params[0]->type instanceof Name &&
                        !$handler->params[0]->variadic,$handler,'expected one typed exception parameter');
                    $type = $this->name($handler->params[0]->type);
                    $class = 'text('.quoteRs(ltrim($type,'\\')).')';
                    $message = 'None';
                    $checks = 1;
                    $inspect = $this->callback($handler,ignoreExpectationResult:true);
                    $caught = '_exception_'.count($this->lines);
                    $validator = "let $caught = checked_exception";
                } else {
                    [$class,$message,$checks] = $this->exceptionSpec($call,true);
                    if ($negated) $checks = 1;
                    $validator = $negated ? 'check_no_exception' : 'check_exception';
                }
                // What a failed assertion of the callback gives in Pest: it matches, or it is one more exception.
                $takesFailure = $negated ? !self::matchesFailure($class) || $message!=='None' : self::matchesFailure($class);
                $rustChecks = $this->checks-$this->phpChecks;
                $negated = false;
                $this->lines[] = $validator.'(catching(|| -> Result<()> {';
                if ($subject instanceof E\Closure) {
                    $saved = $this->variables;
                    $savedRefs = $this->references;
                    $shared = [];
                    $this->variables = [];
                    foreach ($subject->uses as $use) {
                        $var = $use->var->name;
                        must(isset($saved[$var]),$use,'exception capture');
                        $this->variables[$var] = $saved[$var];
                        if ($use->byRef) {
                            must(($savedRefs[$var] ?? null)===$saved[$var],$use,'unbound exception capture');
                            $shared[$var] = $saved[$var];
                        } elseif (isset($savedRefs[$var])) $this->variables[$var] = $this->localValue($var);
                    }
                    $this->prepareReferences($subject->stmts,$shared);
                    foreach ($subject->stmts as $stmt) $this->statement($stmt);
                    $this->variables = $saved;
                    $this->references = $savedRefs;
                } else {
                    // Arrow functions capture by value. References required by
                    // a nested helper must point at copies in this scope.
                    $outer = $this->variables;
                    $outerRefs = $this->references;
                    $inherited = $outerRefs;
                    foreach ($this->referenceNames($subject->expr) as $name) {
                        unset($inherited[$name]);
                        if (isset($outerRefs[$name],$outer[$name]) && $this->variables[$name]===$outer[$name]) {
                            $this->variables[$name] = $this->localValue($name);
                        }
                    }
                    $this->prepareReferences([$subject->expr],$inherited);
                    // toThrow() discards the result, which runs a PendingCommand.
                    if ($this->pendingArtisan($subject->expr)) {
                        must(!$subject->returnType,$subject,'type of a command in toThrow()');
                        $this->statement(new T\Expression($subject->expr));
                    } else {
                        // PHP's TypeError of a returned value has another text than the evaluator's.
                        $literal = preg_match('/^text\("([^"]*)"\)$/',$class,$known) ? strtolower(ltrim(stripslashes($known[1]),'\\')) : null;
                        must(!$subject->returnType || $message==='None' && $inspect===null
                            || !in_array($literal,[null,'typeerror','error','throwable'],true),$subject,'message of a typed callback in toThrow()');
                        $this->functionResult($subject,$subject->expr);
                    }
                    $this->variables = $outer;
                    $this->references = $outerRefs;
                }
                must(!$takesFailure || $this->checks-$this->phpChecks===$rustChecks,$call,'toThrow() of an assertion made in Rust');
                $this->lines[] = 'Ok(()) }), '.$class.', '.$message.')?;';
                $this->recordCheck($checks);
                if ($inspect !== null) $this->invoke('$args[0]($args[1])',[$inspect,$caught]);
                $actual = 'exception';
                continue;
            }
            must($actual !== 'exception',$call,'unsupported chained exception');
            if ($actual === null) {
                $expr = $this->value($subject);
                $literalSubject = $expr;
                // Expected values can inline a helper with checks before this check is recorded.
                $actual = $root = 'actual_'.$this->subjects++;
                $this->lines[] = "let $actual = $expr;";
            }
            $this->markAssertion($call);
            if (isset($this->extensions[$method])) {
                $this->extension($call,$actual,$negated);
                $negated = false;
                continue;
            }
            if (in_array($method,['sequence','match','when','unless'],true)) {
                $id = spl_object_id($call);
                $outer = $this->oppositeChecks[$id] ?? null;
                unset($this->oppositeChecks[$id]);
                $label = $negated ? 'control_'.count($this->lines) : $outer;
                if ($negated) $this->lines[] = "let _$label = '$label: {";
                $this->fluentOperator($call,$actual,$method,$label);
                if ($negated) {
                    $this->lines[] = 'false };';
                    $this->lines[] = $outer!==null ? "if !_$label { break '$outer true; }"
                        : 'assert!(_'.$label.', "unexpected match for '.$method.'");';
                }
                $negated = false;
                continue;
            }
            if ($method==='json') {
                must(!$negated,$call,'negated JSON conversion');
                argsOf($call,0);
                $this->lines[] = 'if !matches!(&'.$actual.', Text(_)) { return Err("expected JSON string".into()); }';
                $decoded = $this->invoke('expectationJson($args[0])',[$actual.'.clone()']);
                $this->recordCheck(2);
                $actual = $root = $decoded;
                continue;
            }
            $formats = ['toBeDigits','toBeAlpha','toBeAlphaNumeric','toBeLowercase','toBeUppercase',
                'toBeSnakeCase','toBeKebabCase','toBeCamelCase','toBeStudlyCase','toBeUuid','toBeUlid',
                'toBeEmail','toBeUrl','toBeSlug','toBeIpAddress','toBeMacAddress','toBeHostname',
                'toBeDomain','toBeBase64','toBeHexadecimal'];
            $format = in_array($method,$formats,true);
            $arity = match ($method) {
                'toHaveSnakeCaseKeys','toHaveKebabCaseKeys','toHaveCamelCaseKeys','toHaveStudlyCaseKeys',
                'toBeList','toBeCallable','toBeResource','toBeInfinite','toBeNan','toBeJson'=>0,
                'toBeBetween'=>2,
                'toHaveLength','toHaveSameSize','toContainOnlyInstancesOf','toMatchConstraint',
                'toHaveProperties','toMatchObject'=>1,
                'toHaveProperty'=>min(2,count($call->args)),
                'toContainEqual'=>count($call->args),
                default=>$format ? 0 : null,
            };
            if ($this->testingApi && ($format || in_array($method,['toMatch','toBeInstanceOf','toEqual','toEqualCanonicalizing','toEqualWithDelta','toBeIn'],true) ||
                ($method==='toHaveKey' && count($call->args)>1 && (string)$call->args[1]->name!=='message'))) {
                $count = $format ? 0 : ($method==='toEqualWithDelta' || $method==='toHaveKey' ? 2 : 1);
                $args = argsOf($call,count($call->args)===$count+1 ? $count+1 : $count);
                $message = count($args)>$count ? array_pop($args) : null;
                $values = array_map(fn($arg)=>$arg instanceof E\ClassConstFetch && $arg->class instanceof E\Variable &&
                    $arg->name instanceof Identifier && (string)$arg->name==='class'
                    ? $this->invoke('get_class($args[0])',[$this->value($arg->class)]) : $this->value($arg),$args);
                $want = match ($count) { 0=>'Null', 1=>$values[0], default=>"Array(vec![(Int(0), $values[0]), (Int(1), $values[1])])" };
                $detail = $this->assertionDetail($call,$method,$message);
                $this->recordCheck();
                $this->emitPredicate($call,$this->holds($actual,$method==='toHaveKey' ? 'toHaveKeyWith' : $method,$want,$actual===$root ? $literalSubject : null),$detail,$negated);
                $negated = false;
                continue;
            }
            if ($arity!==null) {
                must($arity || !in_array($method,['toHaveProperty','toContainEqual'],true),$call,'missing argument');
                $args = argsOf($call,count($call->args)===$arity+1 ? $arity+1 : $arity);
                $message = count($args)>$arity ? array_pop($args) : null;
                $inputs = [$actual.'.clone()'];
                foreach ($args as $arg) $inputs[] = $this->value($arg);
                $detail = $this->assertionDetail($call,$method,$message);
                $function = $format ? 'formatPredicate' : 'valuePredicate';
                $result = $this->invoke($function."('".$method."',...\$args)",$inputs);
                if ($format) {
                    $this->recordCheck();
                } else {
                    ++$this->checks;
                    $this->lines[] = 'let Int(_evaluated) = '.$result.'.get(&Int(1))? else { return Err("invalid check count".into()); };';
                    $this->lines[] = '_checks.set(_checks.get() + usize::try_from(_evaluated)?);';
                    $result .= '.get(&Int(0))?';
                }
                $this->emitPredicate($call,'('.$result.' == Bool(true))',$detail,$negated);
                $negated = false;
                continue;
            }
            if ($method==='toMatch') {
                $args = argsOf($call,count($call->args)===2 ? 2 : 1);
                $pattern = $args[0];
                $matches = $this->invoke('regexMatches($args[0],$args[1])',[$actual.'.clone()',$this->value($pattern)]);
                $detail = $this->assertionDetail($call,$method,$args[1] ?? null);
                $this->emitPredicate($call,'('.$matches.' == Bool(true))',$detail,$negated);
                $negated = false;
                $this->recordCheck();
                continue;
            }
            if ($method==='toBeInstanceOf') {
                $args = argsOf($call,count($call->args)===2 ? 2 : 1);
                $type = $args[0];
                if ($type instanceof E\ClassConstFetch && $type->class instanceof E\Variable &&
                    $type->name instanceof Identifier && (string)$type->name==='class') {
                    $class = $this->invoke('get_class($args[0])',[$this->value($type->class)]);
                } else {
                    $class = $this->value($type);
                }
                $detail = $this->assertionDetail($call,$method,$args[1] ?? null);
                $result = $this->invoke('instanceMatches($args[0],$args[1])',[$actual.'.clone()',$class]);
                $this->emitPredicate($call,'('.$result.' == Bool(true))',$detail,$negated);
                $this->recordCheck();
                $negated = false;
                continue;
            }
            if (in_array($method,['toBeFile','toBeReadableFile','toBeWritableFile',
                'toBeDirectory','toBeReadableDirectory','toBeWritableDirectory'],true)) {
                $args = argsOf($call,$call->args ? 1 : 0);
                $detail = $this->assertionDetail($call,$method,$args[0] ?? null);
                $directory = str_ends_with($method,'Directory') ? 'true' : 'false';
                $access = str_contains($method,'Readable') ? 'read' : (str_contains($method,'Writable') ? 'write' : '');
                $pair = $this->invoke('localPathState($args[0],'.$directory.',"'.$access.'")',[$actual.'.clone()']);
                $this->lines[] = 'let _exists = '.$pair.'.get(&Int(0))? == Bool(true);';
                $this->lines[] = 'let _accessible = '.$pair.'.get(&Int(1))? == Bool(true);';
                $this->lines[] = 'assert_eq!(_exists && _accessible, '.($negated?'false':'true').', '.$detail.');';
                // PHPUnit checks access only after the existence check succeeds.
                $this->recordCheck();
                if ($access!=='') {
                    $this->lines[] = 'if _exists {';
                    $this->recordCheck();
                    $this->lines[] = '}';
                }
                $negated = false;
                continue;
            }
            if (in_array($method,['toEqual','toEqualCanonicalizing','toEqualWithDelta'],true)) {
                $delta = $method==='toEqualWithDelta';
                $arity = $delta ? 2 : 1;
                $args = argsOf($call,count($call->args)===$arity+1 ? $arity+1 : $arity);
                $values = [$actual.'.clone()',$this->value($args[0])];
                if ($delta) $values[] = $this->value($args[1]);
                $params = $delta ? '$args[1],$args[2]' : '$args[1]';
                $same = $this->invoke('equality($args[0],"'.$method.'",'.$params.')',$values);
                $detail = $this->assertionDetail($call,$method,$args[$arity] ?? null);
                $this->emitPredicate($call,'('.$same.' == Bool(true))',$detail,$negated);
                $negated = false;
                $this->recordCheck();
                continue;
            }
            if ($method==='toBeIn') {
                $args = argsOf($call,count($call->args)===2 ? 2 : 1);
                $list = $this->value($args[0]);
                $this->lines[] = 'let _choices = '.$list.';';
                $detail = $this->assertionDetail($call,$method,$args[1] ?? null);
                // Strings support toContain, but Pest requires an iterable here.
                $this->lines[] = 'if !matches!(_choices, Array(_) | Object(_)) { return Err("expected iterable for toBeIn".into()); }';
                $predicate = $this->membership('_choices','toContain',$actual.'.clone()');
                $this->emitPredicate($call,$predicate,$detail,$negated);
                $negated = false;
                $this->recordCheck();
                continue;
            }
            if ($method==='toHaveKey' && count($call->args)===2 && (string)$call->args[1]->name==='message') {
                $predicate = $this->membership($actual,$method,$this->value($call->args[0]->value));
                $this->emitPredicate($call,$predicate,$this->assertionDetail($call,$method,$call->args[1]->value),$negated);
                $this->recordCheck();
                $negated = false;
                continue;
            }
            if ($method==='toHaveKey' && count($call->args)>1) {
                $args = argsOf($call,count($call->args)===3 ? 3 : 2);
                $values = [$actual.'.clone()',$this->value($args[0]),$this->value($args[1])];
                $detail = $this->assertionDetail($call,$method,$args[2] ?? null);
                $match = $this->invoke('keyEquals($args[0],$args[1],$args[2])',$values);
                $this->emitPredicate($call,'('.$match.' == Bool(true))',$detail,$negated);
                $negated = false;
                $this->recordCheck();
                continue;
            }
            if ($method==='toHaveKeys') {
                $args = argsOf($call,count($call->args)===2 ? 2 : 1);
                $keys = $args[0];
                $detail = $this->assertionDetail($call,$method,$args[1] ?? null);
                if (!$keys instanceof E\Array_) {
                    $list=$this->value($keys);
                    $this->lines[]='let Array(_keys) = '.$list.' else { return Err("expected key list".into()) };';
                    $this->lines[]='for (_, _key) in _keys {';
                    $predicate=$this->membership($actual,'toHaveKey','_key');
                    $this->lines[]='assert!('.($negated?'!':'').$predicate.', '.$detail.');';
                    $this->recordCheck();
                    $this->lines[]='}';
                    $negated=false;
                    continue;
                }
                must((bool)$keys->items,$call,'literal key list');
                foreach ($keys->items as $item) {
                    must($item && !$item->byRef && !$item->unpack && !$item->key &&
                        ($this->simpleKey($item->value) || $item->value instanceof E\ClassConstFetch || $item->value instanceof S\String_ || $item->value instanceof E\Variable ||
                            $item->value instanceof E\PropertyFetch || $item->value instanceof E\ArrayDimFetch),$call,'simple keys');
                    $key = $this->key($item->value);
                    $predicate = $this->membership($actual,'toHaveKey',$key);
                    $this->lines[] = 'assert!('.($negated?'!':'').$predicate.', '.$detail.');';
                    $this->recordCheck();
                }
                $negated = false;
                continue;
            }
            if ($method==='toUse' && $negated) {
                [$dependencies] = argsOf($call,1);
                $forbidden = $this->value($dependencies);
                $rows = $this->invoke('applicationDependencies($args[0])',[$actual.'.clone()']);
                $this->lines[] = 'let Array(_deps) = '.$forbidden.' else { return Err("expected dependencies".into()) };';
                $this->lines[] = 'if _deps.is_empty() { return Err("empty dependency list".into()); }';
                $this->lines[] = 'for (_, _dep) in _deps {';
                $this->lines[] = 'let Text(_name) = _dep else { return Err("expected dependency name".into()) };';
                $this->lines[] = 'check_architecture(&'.$rows.', "toUse", std::str::from_utf8(&_name)?, true)?;';
                $this->lines[] = '}';
                $this->recordCheck();
                $negated = false;
                continue;
            }
            if ($method==='toMatchArray' && $negated) {
                $parts=argsOf($call,count($call->args)===2?2:1);
                $matches=$parts[0];
                if (isset($parts[1])) must($parts[1] instanceof S\String_,$call,'subset message');
                must($matches instanceof E\Array_ && $matches->items,$call,'literal subset required');
                $expected = $this->value($matches);
                $array = $this->invoke('(is_object($args[0]) && method_exists($args[0],"toArray") ? $args[0]->toArray() : (array)$args[0])',
                    [$actual.'.clone()']);
                $this->lines[] = 'let Array(_expected) = '.$expected.' else { return Err("expected subset".into()) };';
                $this->lines[] = 'let Array(_actual) = '.$array.' else { return Err("expected array".into()) };';
                $this->lines[] = 'let mut _matches = true; for (_key,_item) in _expected {';
                $this->lines[] = 'let Some((_,_got)) = _actual.iter().find(|(k,_)| *k == _key) else { _matches = false; break; };';
                $same = $this->invoke('equality($args[0],"toEqual",$args[1])',
                    ['_got.clone()','_item']);
                $this->lines[] = 'if '.$same.' != Bool(true) { _matches = false; break; } }';
                $this->lines[] = 'assert!(!_matches, "unexpected array subset");';
                $this->recordCheck();
                $negated = false;
                continue;
            }
            if ($method === 'toMatchArray' && !$negated) {
                $parts=argsOf($call,count($call->args)===2?2:1);
                $matches=$parts[0];
                if (isset($parts[1])) must($parts[1] instanceof S\String_,$call,'subset message');
                // Materialize the subject once, after evaluating the expected
                // values. Keep an existing array borrowed, and preserve the
                // original object for any subsequent chained assertions.
                $project=function () use ($actual): string {
                    if (!$this->calls) return $actual;
                    $array='_as_array_'.count($this->lines);
                    $this->lines[]='let '.$array.'_owned;';
                    $this->lines[]='let '.$array.' = match &'.$actual.' { value @ Array(_) => value, other => {';
                    $converted=$this->invoke('(is_object($args[0]) && method_exists($args[0],"toArray") ? $args[0]->toArray() : (array)$args[0])',
                        ['other.clone()']);
                    $this->lines[]=$array.'_owned = '.$converted.'; &'.$array.'_owned } };';
                    return $array;
                };
                if ($matches instanceof E\PropertyFetch || $matches instanceof E\Variable || $matches instanceof E\FuncCall ||
                    $matches instanceof E\ArrayDimFetch || $matches instanceof E\MethodCall || $matches instanceof E\StaticCall || ($matches instanceof E\Array_ &&
                    array_filter($matches->items,static fn($item)=>$item && ($item->unpack || !$item->key || $item->key instanceof E\PropertyFetch)))) {
                    $expected = $this->value($matches);
                    $this->lines[] = 'let Array(_subset) = '.$expected.' else { return Err("expected array subset".into()) };';
                    $array=$project();
                    $this->lines[] = 'for (_key, _wanted) in _subset {';
                    $same = $this->invoke('equality($args[0],"toEqual",$args[1])',
                        [$array.'.get(&_key)?','_wanted']);
                    $this->lines[] = 'assert_eq!('.$same.', Bool(true));';
                    $this->recordCheck(2);
                    $this->lines[] = '}';
                    continue;
                }
                must($matches instanceof E\Array_ && $matches->items,$call,'literal subset required');
                $expectedItems=[];
                foreach ($matches->items as $item) {
                    must($item && !$item->unpack && !$item->byRef && $item->key && $this->simpleKey($item->key),$call,'unsupported subset');
                    $key = $this->key($item->key);
                    $rhs = $this->value($item->value);
                    $expectedItems[]=[$item,$key,$rhs];
                }
                $array=$project();
                foreach ($expectedItems as [$item,$key,$rhs]) {
                    $itemValue = '_subset_'.count($this->lines);
                    $this->lines[] = 'let '.$itemValue.' = '.$array.'.get(&'.$key.')?;';
                    $literal = $item->value instanceof S\String_ || $item->value instanceof S\Int_;
                    if ($literal && !$this->calls) {
                        $this->lines[] = 'assert!('.$itemValue.'.check("subsetEqual", &'.$rhs.')?);';
                        continue;
                    }
                    // Pest uses assertEquals. Let PHPUnit compare ambiguous operands,
                    // e.g. a decimal string from PostgreSQL against an integer.
                    if ($literal) {
                        $this->lines[] = 'if let Ok(equal) = '.$itemValue.'.check("subsetEqual", &'.$rhs.') { assert!(equal); } else {';
                    }
                    $same = $this->invoke('equality($args[0],"toEqual",$args[1])',[$itemValue,$rhs]);
                    $this->lines[] = 'assert_eq!('.$same.', Bool(true));';
                    if ($literal) $this->lines[] = '}';
                    $this->recordCheck(2);
                }
                continue;
            }
            if ($method==='toMatchSnapshot') {
                must(!$negated && !$call->args && $this->sourcePath!==null && ($at=strrpos($this->sourcePath,'/tests/'))!==false,$call,'snapshot option');
                $file = 'tests/.pest/snapshots/'.preg_replace('/\.php$/D','',substr($this->sourcePath,$at+7)).'/'.
                    preg_replace('/[^a-zA-Z0-9_\x80-\xff]/','_',str_replace('_','__',$this->caseName));
                // Rows whose names differ only in what a file name loses share it, and Pest goes on counting.
                if ($this->snapshots[0]!==$file) $this->snapshots = [$file,0,0,''];
                if ($this->snapshots[3]!==$label=$this->caseName) $this->snapshots = [$file,$this->snapshots[1],$this->snapshots[1],$label];
                ++$this->snapshots[1];
                $pair = $this->invoke('snapshotPair($args[0],'.var_export($file,true).','.$this->snapshots[2].')',[$actual.'.clone()']);
                $this->lines[] = 'assert!('.$pair.'.get(&Int(0))?.check("toBe", &'.$pair.'.get(&Int(1))?)?, "toMatchSnapshot at PHP line '.$call->name->getStartLine().'");';
                $this->recordCheck();
                continue;
            }
            $zero = ['toBeTrue','toBeFalse','toBeNull','toBeString','toBeInt','toBeArray','toBeBool','toBeEmpty',
                'toBeNumeric','toBeFloat','toBeScalar','toBeObject','toBeTruthy','toBeFalsy','toBeIterable'];
            $one = ['toBe','toContain','toStartWith','toEndWith','toHaveCount','toHaveKey','toBeGreaterThan','toBeLessThan','toBeGreaterThanOrEqual','toBeLessThanOrEqual'];
            must(in_array($method,[...$zero,...$one],true),$call,'unsupported '.$method);
            if ($method==='toContain' && count($call->args)===1 && ($call->args[0]->unpack ?? false)) {
                $values = $this->value($call->args[0]->value);
                $this->lines[] = 'let Array(_items) = '.$values.' else { return Err("expected array spread".into()); };';
                if ($negated) $this->lines[] = 'let mut _all_found = true;';
                $this->lines[] = 'for (_, _item) in _items {';
                $predicate = $this->membership($actual,'toContain','_item');
                if ($negated) $this->lines[] = 'if !('.$predicate.') { _all_found = false; break; }';
                else {
                    $this->lines[] = 'assert!('.$predicate.');';
                    $this->recordCheck();
                }
                $this->lines[] = '}';
                if ($negated) {
                    $this->lines[] = 'assert!(!_all_found);';
                    $this->recordCheck();
                }
                $negated = false;
                continue;
            }
            if ($method==='toContain' && count($call->args)>1) {
                $values = [];
                foreach (argsOf($call,count($call->args)) as $arg) {
                    $local = '_needle_'.count($this->lines);
                    $value = $this->value($arg);
                    $this->lines[] = "let $local = $value;";
                    $values[] = $local;
                }
                // OppositeExpectation negates the entire variadic call.
                if ($negated) $this->lines[] = 'let mut _all_found = true;';
                foreach ($values as $needle) {
                    if ($negated) $this->lines[] = 'if _all_found {';
                    $predicate = $this->membership($actual,'toContain',$needle);
                    $this->lines[] = $negated ? '_all_found = '.$predicate.'; }' : 'assert!('.$predicate.');';
                    if (!$negated) $this->recordCheck();
                }
                if ($negated) {
                    $this->lines[] = 'assert!(!_all_found);';
                    $this->recordCheck();
                }
                $negated = false;
                continue;
            }
            $arity = in_array($method,$zero,true) ? 0 : 1;
            $hasMessage = !in_array($method,['toHaveKey','toContain'],true) && count($call->args)===$arity+1;
            $args = argsOf($call,$arity+(int)$hasMessage);
            $message = $hasMessage ? array_pop($args) : null;
            $expected = $args ? $this->value($args[0]) : 'Null';
            $detail = $this->assertionDetail($call,$method,$message);
            $predicate = $actual.'.check("'.$method.'", &'.$expected.')?';
            if (!$this->testingApi && in_array($method,['toHaveKey','toContain'],true)) {
                $predicate = $this->membership($actual,$method,$expected);
            }
            if ($this->testingApi) {
                $inclusive = in_array($method,['toBeGreaterThanOrEqual','toBeLessThanOrEqual'],true);
                $this->recordCheck($inclusive ? 2 : 1);
                $this->emitPredicate($call,$this->holds($actual,$method,$expected,$actual===$root ? $literalSubject : null),$detail,$negated);
                $negated = false;
                continue;
            }
            if ($method==='toBeIterable' && $this->calls) {
                // Object handles can implement Traversable without being arrays.
                $iterable = $this->invoke('is_iterable($args[0])',[$actual.'.clone()']);
                $predicate = '('.$iterable.' == Bool(true))';
            }
            if ($this->calls && in_array($method,['toBeGreaterThan','toBeGreaterThanOrEqual','toBeLessThan','toBeLessThanOrEqual'],true)) {
                // Compare native PHP strings and dates in their own domain, without a float round-trip.
                $holds = match ($method) {
                    'toBeGreaterThan'=>'$a > $b','toBeLessThan'=>'$a < $b',
                    'toBeGreaterThanOrEqual'=>'atLeast($a,$b)','toBeLessThanOrEqual'=>'atLeast($b,$a)',
                };
                $comparison = $this->invoke('(static fn($a,int|float|string|\\DateTimeInterface $b) => '.$holds.')($args[0],$args[1])',[$actual.'.clone()',$expected]);
                $predicate = '('.$comparison.' == Bool(true))';
            }
            if ($this->calls && in_array($method,['toHaveCount','toBeEmpty'],true)) {
                // Keep the original object for subsequent assertions in the chain.
                $this->lines[] = 'let _matched = if matches!('.$actual.', Object(_)) {';
                if ($method==='toBeEmpty') {
                    $empty = $this->invoke('($args[0] instanceof \\EmptyIterator || (is_countable($args[0]) && count($args[0]) === 0))',[$actual.'.clone()']);
                    $this->lines[] = $empty.' == Bool(true)';
                } else {
                    $count = $this->invoke('count($args[0])',[$actual.'.clone()']);
                    $this->lines[] = $count.' == '.$expected;
                }
                $this->lines[] = '} else { '.$predicate.' };';
                $predicate = '_matched';
            }
            $inclusive = in_array($method,['toBeGreaterThanOrEqual','toBeLessThanOrEqual'],true);
            $this->recordCheck($inclusive ? 2 : 1);
            $this->emitPredicate($call,$predicate,$detail,$negated);
            $negated = false;
        }
        must(!$pendingProperty && !$negated && $actual !== null,$x,'incomplete expectation');
    }

    // Whether the class that toThrow() expects, as Rust has it, can be one of a failed assertion. One that only
    // the run knows can.
    private static function matchesFailure(string $class): bool
    {
        return !str_starts_with($class,'text(') || str_contains($class,'PHPUnit') ||
            in_array($class,['text("Exception")','text("Throwable")','text("RuntimeException")','text("Stringable")'],true);
    }

    private function exceptionSpec(E\MethodCall $call, bool $inline = false): array
    {
        must(in_array(count($call->args),[1,2],true),$call,'unsupported exception signature');
        $args = argsOf($call,count($call->args));
        $type = $args[0];
        if ($inline && $type instanceof E\ClassConstFetch && $type->class instanceof E\Variable &&
            $type->name instanceof Identifier && (string)$type->name==='class') {
            $class=$this->invoke('(static fn(\Throwable $error)=>$error::class)($args[0])',[$this->value($type->class)]);
        } elseif ($inline && $type instanceof E\Variable && is_string($type->name) &&
            str_starts_with($this->variables[$type->name] ?? '','_dataset_')) {
            $class = $this->invoke('(is_string($args[0]) && is_a($args[0],\\Throwable::class,true) ? $args[0] : throw new \\PestRustUnit\\Stopped("Expected exception class"))',
                [$this->value($type)]);
        } else {
            must($type instanceof E\ClassConstFetch && $type->class instanceof Name &&
                $type->name instanceof Identifier && (string)$type->name==='class',$type,'literal exception class');
            $class = 'text('.quoteRs(ltrim($this->name($type->class),'\\')).')';
        }
        if ($inline && isset($args[1]) && ($args[1] instanceof E\Ternary || $args[1] instanceof E\Variable || $args[1] instanceof E\ClassConstFetch ||
            $args[1] instanceof E\ArrayDimFetch || $args[1] instanceof E\ConstFetch || $args[1] instanceof E\BinaryOp\Concat ||
            ($args[1] instanceof E\MethodCall &&
                ($args[1]->var instanceof E\ClassConstFetch || $args[1]->var instanceof E\StaticCall)) ||
            $args[1] instanceof E\Cast\String_ || $args[1] instanceof S\InterpolatedString || called($args[1],['__','trans','sprintf']))) {
            $message = 'Some('.$this->invoke('requireMessage($args[0])',[$this->value($args[1])]).')';
        } else $message = isset($args[1]) ? 'Some(text('.quoteRs(lit($args[1])).'))' : 'None';
        return [$class,$message,count($args)];
    }

    private function repeatedString(E $x): bool
    {
        if (!called($x,['str_repeat'])) return false;
        [$text,$count] = argsOf($x,2);
        return $text instanceof S\String_ && $count instanceof S\Int_ && $count->value >= 0;
    }

    // A named row can build a string from literal arguments. Never run
    // helper code during discovery or defer side effects until after setup.
    private function datasetBuilder(E $value): bool
    {
        if ($value instanceof E\MethodCall && called($value->var,['fake']) && !$value->var->args &&
            $value->name instanceof Identifier && (string)$value->name==='uuid' && !$value->args) return true;
        if ($value instanceof E\New_ && $value->class instanceof T\Class_ && !$value->args &&
            !$value->class->extends && count($value->class->implements)===1 &&
            $this->name($value->class->implements[0],true)==='\JsonSerializable' &&
            count($value->class->stmts)===1 && ($method=$value->class->getMethod('jsonSerialize')) &&
            $method->isPublic() && !$method->params && count($method->stmts ?? [])===1 &&
            $method->stmts[0] instanceof T\Return_ && $method->stmts[0]->expr)
            return $this->datasetBuilder($method->stmts[0]->expr);
        if (called($value,['collect','chr']) && count($value->args)===1 && $this->literalValue($value->args[0]->value)) return true;
        if ($value instanceof E\New_ && $value->class instanceof Name &&
            (in_array($this->name($value->class),['\\RuntimeException','\\Exception','\\DateTimeZone','\\DateTimeImmutable',
                '\\Laravel\\Vapor\\VaporJobTimedOutException'],true) ||
                (str_starts_with($this->name($value->class),'\\App\\') && str_ends_with((string)$value->class,'Data')))) {
            foreach (argsOf($value,count($value->args)) as $arg) if (!$this->datasetBuilder($arg)) return false;
            return true;
        }
        if ($value instanceof E\MethodCall && $value->name instanceof Identifier && (string)$value->name==='toToken' &&
            !$value->args && $value->var instanceof E\New_) return $this->datasetBuilder($value->var);
        if ($value instanceof E\Closure && !$value->uses && !$value->byRef && !$value->attrGroups) return true;
        if (($value instanceof E\New_ || ($value instanceof E\StaticCall && !$value->args &&
            $value->name instanceof Identifier && (string)$value->name!=='__construct')) && $value->class instanceof Name) {
            $class = ltrim($this->name($value->class,true),'\\');
            $method = $value instanceof E\New_ ? '__construct' : (string)$value->name;
            if (isset($this->dataFactories[$class][$method])) {
                foreach (argsOf($value,count($value->args)) as $arg) if (!$this->datasetBuilder($arg)) return false;
                $this->sourceHashes[$class] = $this->dataFactories[$class][$method];
                return true;
            }
        }
        if (called($value,['file_get_contents']) && count($value->args)===1) {
            [$path] = argsOf($value,1);
            if (!$path instanceof E\BinaryOp\Concat || !$path->right instanceof S\String_ ||
                !preg_match('~^/database/schema/[a-zA-Z0-9_-]+\.sql$~D',$path->right->value) ||
                !called($path->left,['dirname'])) return false;
            [$dir,$depth] = argsOf($path->left,2);
            return $dir instanceof S\String_ && $dir->getAttribute('sourceDirectory') &&
                $depth instanceof S\Int_ && $depth->value>=1 && $depth->value<=8 &&
                basename(dirname($dir->value,$depth->value-1))==='tests';
        }
        if (called($value,['random_int']) && count($value->args)===2) {
            [$min,$max] = argsOf($value,2);
            return $min instanceof S\Int_ && $max instanceof S\Int_ && $min->value<=$max->value;
        }
        if (called($value,['random_bytes']) && count($value->args)===1) {
            [$length] = argsOf($value,1);
            return $length instanceof S\Int_ && $length->value>0 && $length->value<=1024;
        }
        // A keyed row is built inside its case, where the test classes and the application are loaded.
        if ($value instanceof E\StaticCall && $value->class instanceof Name && $value->name instanceof Identifier &&
            str_starts_with($this->name($value->class,true),'\\Tests\\')) {
            $built = true;
            foreach ($value->args as $arg) $built = $built && $arg instanceof PhpParser\Node\Arg && !$arg->name && !$arg->unpack &&
                !$arg->byRef && ($this->literalValue($arg->value) || $this->datasetBuilder($arg->value));
            if ($built) return true;
        }
        if ($value instanceof E\MethodCall && !$value->args && $value->name instanceof Identifier && (string)$value->name==='getFileName' &&
            $value->var instanceof E\New_ && $value->var->class instanceof Name && $this->name($value->var->class,true)==='\\ReflectionClass')
            return count($value->var->args)===1 && $value->var->args[0]->value instanceof E\ClassConstFetch;
        if (called($value,['uniqid']) && !$value->args) return true;
        if (called($value,['now','today']) && !$value->args) return true;
        if ($value instanceof E\FuncCall && $value->name instanceof Name && $value->name->isUnqualified() &&
            $this->arrayFixtureHelper((string)$value->name)) {
            foreach (argsOf($value,count($value->args)) as $arg) if (!$this->datasetBuilder($arg)) return false;
            return true;
        }
        if ($value instanceof E\StaticCall && $value->class instanceof Name && $value->name instanceof Identifier &&
            $this->name($value->class,true)==='\Illuminate\Support\Str' && (string)$value->name==='random' &&
            count($value->args)===1 && $value->args[0]->value instanceof S\Int_ &&
            $value->args[0]->value->value>=0 && $value->args[0]->value->value<=1024) return true;
        if ($value instanceof E\MethodCall && $value->name instanceof Identifier && (string)$value->name==='getContent' && !$value->args &&
            $value->var instanceof E\MethodCall && $value->var->name instanceof Identifier && (string)$value->var->name==='image' &&
            ($fake=$value->var->var) instanceof E\StaticCall && $fake->class instanceof Name && $fake->name instanceof Identifier &&
            $this->name($fake->class,true)==='\Illuminate\Http\UploadedFile' && (string)$fake->name==='fake' && !$fake->args) {
            foreach (argsOf($value->var,3) as $arg) if (!$this->literalValue($arg)) return false;
            return true;
        }
        if ($value instanceof E\New_ && $value->class instanceof Name &&
            (str_starts_with($this->name($value->class),'\\App\\') && !$value->args ||
             $this->name($value->class)==='\\Illuminate\\Pagination\\Cursor')) {
            foreach (argsOf($value,count($value->args)) as $arg) if (!$this->datasetBuilder($arg)) return false;
            return true;
        }
        if (($value instanceof E\StaticCall && $value->class instanceof Name &&
            in_array($this->name($value->class),['\\Carbon\\Carbon','\\Carbon\\CarbonImmutable','\\Illuminate\\Support\\Carbon'],true) &&
            (string)$value->name==='parse') ||
            ($value instanceof E\MethodCall && $value->name instanceof Identifier &&
            in_array((string)$value->name,['encode','setTime','format','subDay','addDay','subDays','addDays','subYear','addYear','toDateString','toArray','toIso8601ZuluString','message'],true) &&
            $this->datasetBuilder($value->var))) {
            foreach (argsOf($value,count($value->args)) as $arg) if (!$this->datasetBuilder($arg)) return false;
            return true;
        }
        if ($value instanceof E\Ternary && $this->literalValue($value->cond) && $value->if &&
            $this->datasetBuilder($value->if) && $this->datasetBuilder($value->else)) return true;
        if ($value instanceof E\StaticCall && $value->class instanceof Name && $value->name instanceof Identifier &&
            $this->name($value->class,true)==='\\Illuminate\\Support\\Str' && !$value->args &&
            in_array((string)$value->name,['uuid','orderedUuid'],true)) return true;
        if ($value->hasAttribute('providerCell')) return true;
        if ($value->getAttribute('boundedInputMap') || $value->getAttribute('uuidDataset') || $this->constantValue($value) || $this->repeatedString($value)) return true;
        if ($value instanceof E\ArrayDimFetch && $value->var instanceof E\Array_ && $value->dim &&
            $this->constantValue($value->dim)) return $this->datasetBuilder($value->var);
        if ($value instanceof E\StaticCall && $value->class instanceof Name && $value->name instanceof Identifier &&
            ($this->indexedBuilder($value) || (str_starts_with($this->name($value->class),'\\Tests\\Support\\Payloads\\') &&
                in_array((string)$value->name,['valid','composition','emailAction','finishAction'],true)) ||
             ($this->name($value->class)==='\\Illuminate\\Support\\Arr' && (string)$value->name==='except'))) {
            foreach ($value->args as $arg) {
                if (!$arg instanceof PhpParser\Node\Arg || $arg->byRef || $arg->unpack ||
                    !$this->datasetBuilder($arg->value)) return false;
            }
            return true;
        }
        if ($value instanceof E\Cast\Double || $value instanceof E\UnaryMinus || $value instanceof E\Cast\Object_ ||
            $value instanceof E\Cast\Int_ || $value instanceof E\Cast\String_) return $this->datasetBuilder($value->expr);
        if ($value instanceof E\ArrowFunction && !$value->byRef && !$value->attrGroups) return true;
        if ($value instanceof E\BinaryOp && in_array($value->getOperatorSigil(),['+','-','*','/','%','.'],true)) {
            return $this->datasetBuilder($value->left) && $this->datasetBuilder($value->right);
        }
        if ($value instanceof E\Array_) {
            foreach ($value->items as $item) {
                if (!$item || $item->byRef || ($item->key && !$this->constantValue($item->key) &&
                    !($item->key instanceof E\StaticCall && $item->key->name instanceof Identifier &&
                        (string)$item->key->name==='repeat' && $this->datasetBuilder($item->key))) ||
                    !$this->datasetBuilder($item->value)) return false;
            }
            return true;
        }
        if ($value instanceof E\StaticCall && $value->class instanceof Name && $value->name instanceof Identifier &&
            (string)$value->name==='repeat' && $this->name($value->class)==='\\Illuminate\\Support\\Str') {
            foreach (argsOf($value,2) as $arg) if (!$this->datasetBuilder($arg)) return false;
            return true;
        }
        if (called($value,['date','strtotime','strlen','intdiv','range','str_split','chunk_split','array_replace','array_replace_recursive','array_diff','array_unique','str_repeat','array_values','array_keys','array_combine','str_replace','strtolower','strtoupper','implode','array_merge','array_fill',
            'trim','substr','sprintf','base64_encode','array_fill_keys','array_slice','hash','md5','sha1','bin2hex','rawurlencode','getcwd']) && !$value->isFirstClassCallable()) {
            foreach (argsOf($value,count($value->args)) as $arg) if (!$this->datasetBuilder($arg)) return false;
            return (string)$value->name!=='str_replace' || count($value->args)===3;
        }
        if (!$value instanceof E\FuncCall || !$value->name instanceof Name ||
            !$value->name->isUnqualified() || $value->isFirstClassCallable()) return false;
        if ($value instanceof E\FuncCall && $value->name instanceof Name && $value->name->isUnqualified() &&
            isset($this->helpers[(string)$value->name])) {
            $fn=$this->helpers[(string)$value->name][0];
            if ($fn instanceof T\Function_ && !$fn->byRef && $fn->returnType instanceof Identifier &&
                in_array((string)$fn->returnType,['array','string'],true) &&
                !array_filter($value->args,fn($arg)=>!$arg instanceof PhpParser\Node\Arg ||
                    $arg->byRef || $arg->unpack || !$this->literalValue($arg->value))) return true;
        }
        $fn = $this->helpers[(string)$value->name][0] ?? null;
        if ($this->arrayFixtureHelper((string)$value->name)) {
            foreach ($value->args as $arg) {
                if ($arg->byRef || $arg->unpack || !$this->datasetBuilder($arg->value)) return false;
            }
            return true;
        }
        if ($fn && !$fn->byRef && count($fn->stmts)===1 && $fn->stmts[0] instanceof T\Return_) {
            $result = $fn->stmts[0]->expr;
            if ($result instanceof E\Array_ || $result instanceof E\ArrowFunction || called($result,['array_replace_recursive','array_merge'])) {
                foreach ($value->args as $arg) {
                    if ($arg->byRef || ($arg->unpack && !called($arg->value,['array_fill'])) || !$this->datasetBuilder($arg->value)) return false;
                }
                if ($result instanceof E\ArrowFunction) return true;
                if (!(new PhpParser\NodeFinder)->findFirst($result,static fn($node)=>
                    $node instanceof E && !($node instanceof E\Array_ || $node instanceof E\Variable ||
                        $node instanceof S\String_ || $node instanceof S\Int_ || $node instanceof E\ConstFetch ||
                        (called($node,['array_filter','array_replace_recursive','array_merge']) && count($node->args)<=2)))) return true;
            }
        }
        if ($fn && $fn->returnType instanceof Identifier && (string)$fn->returnType==='array' &&
            count($fn->stmts)===3 && $fn->stmts[1] instanceof T\For_ && $fn->stmts[2] instanceof T\Return_) {
            foreach (argsOf($value,1) as $arg) if (!$arg instanceof S\Int_ || $arg->value>1000) return false;
            foreach ((new PhpParser\NodeFinder)->findInstanceOf($fn->stmts,E\FuncCall::class) as $call) {
                if (!$call->name instanceof Name || !isset($this->helpers[(string)$call->name])) return false;
            }
            return true;
        }
        if ($fn && count($fn->params)===1 && !$fn->params[0]->byRef &&
            $fn->params[0]->type instanceof Identifier && (string)$fn->params[0]->type==='int' &&
            $fn->returnType instanceof Identifier && (string)$fn->returnType==='string' &&
            count($fn->stmts)===4 && $fn->stmts[2] instanceof T\While_ && $fn->stmts[3] instanceof T\Return_) {
            [$size] = argsOf($value,1);
            if ((new PhpParser\NodeFinder)->findFirst([$size],static fn($n)=>$n instanceof E\FuncCall) ||
                !$this->datasetBuilder($size)) return false;
            return !(new PhpParser\NodeFinder)->findFirst($fn->stmts,static fn($node)=>
                ($node instanceof T && !($node instanceof T\Expression || $node instanceof T\While_ ||
                    $node instanceof T\Return_)) || ($node instanceof E && !($node instanceof E\Variable ||
                    $node instanceof S\String_ || $node instanceof S\Int_ || $node instanceof E\Array_ ||
                    $node instanceof E\ArrayDimFetch || $node instanceof E\BinaryOp\Concat ||
                    $node instanceof E\BinaryOp\Plus || $node instanceof E\BinaryOp\Minus ||
                    $node instanceof E\BinaryOp\Greater || $node instanceof E\Assign || $node instanceof E\AssignOp\Minus ||
                    (called($node,['min','mb_strlen','count','ord','chr','str_repeat','implode']) &&
                        !$node->isFirstClassCallable()))));
        }
        if (!$fn || !$fn->returnType instanceof Identifier || !in_array((string)$fn->returnType,['string','array'],true)) return false;
        foreach ($value->args as $arg) {
            if ($arg->byRef || $arg->unpack || !$this->constantValue($arg->value)) return false;
        }
        foreach ($fn->params as $param) {
            if ($param->byRef || !$param->type instanceof Identifier ||
                !in_array((string)$param->type,['string','int','array'],true) ||
                ($param->default && !$this->constantValue($param->default))) return false;
        }
        $body = $this->functionBody($fn->stmts);
        if (!end($body) instanceof T\Return_) return false;
        foreach (array_slice($body,0,-1) as $stmt) {
            if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\Assign ||
                !$stmt->expr->var instanceof E\Variable) return false;
        }
        return !(new PhpParser\NodeFinder)->findFirst($body,static fn($node) =>
            $node instanceof E && !($node instanceof S\String_ || $node instanceof S\InterpolatedString ||
                $node instanceof S\Int_ || $node instanceof S\Float_ || $node instanceof E\Array_ ||
                $node instanceof E\Variable || $node instanceof E\BinaryOp\Concat || $node instanceof E\BinaryOp\Plus ||
                ($node instanceof E\ArrowFunction && !$node->attrGroups && !$node->byRef && count($node->params)===1 &&
                    !$node->params[0]->byRef && $node->static) ||
                (called($node,['array_map']) && count($node->args)===2 && $node->args[0]->value instanceof E\ArrowFunction) ||
                (called($node,['pack','crc32','str_repeat','implode','array_merge','array_replace']) &&
                    !$node->isFirstClassCallable()) ||
                $node instanceof E\BinaryOp\Identical || $node instanceof E\Ternary || $node instanceof E\Assign));
    }

    // A command writing under base_path() and its teardown must agree
    // on the same disposable application root. Only recognize fixed
    // tests/Support/Fixtures subdirectories with an explicit temp prefix.
    private function fixtureOutputDirectory(array $cleanup): ?string
    {
        if (count($cleanup[0] ?? [])!==1) return null;
        $loop = $cleanup[0][0];
        if (!$loop instanceof T\Foreach_ || !$loop->expr instanceof E\Ternary ||
            !called($loop->expr->cond,['glob']) || count($loop->stmts)!==1 ||
            !$loop->stmts[0] instanceof T\Expression || !$loop->stmts[0]->expr instanceof E\ErrorSuppress ||
            !called($loop->stmts[0]->expr->expr,['unlink'])) return null;
        $base = $loop->expr->cond->args[0]->value ?? null;
        if (!called($base,['base_path'])) return null;
        $pattern = $base->args[0]->value ?? null;
        if (!$pattern instanceof E\BinaryOp\Concat || !$pattern->right instanceof S\String_ ||
            $pattern->right->value!=='*' || !$pattern->left instanceof E\BinaryOp\Concat ||
            !$pattern->left->left instanceof S\String_ || !$pattern->left->right instanceof E\ConstFetch) return null;
        $dir = $pattern->left->left->value;
        $prefix = $this->constants[(string)$pattern->left->right->name] ?? null;
        return preg_match('~^tests/Support/Fixtures/[a-zA-Z0-9_-]+/$~D',$dir) &&
            $prefix instanceof S\String_ && str_starts_with($prefix->value,'tmp-') ? $dir : null;
    }

    // Capture whitelisted environment snapshots at case startup, outside
    // catch_unwind, so the cleanup can still read them after a failed check.
    private function environmentCleanup(array $tree): array
    {
        $locals = [];
        foreach ($tree as $i=>$stmt) {
            if (!$stmt instanceof T\Expression) continue;
            $e = $stmt->expr;
            if ($e instanceof E\Assign && $e->var instanceof E\Variable && is_string($e->var->name) &&
                $e->expr instanceof E\Array_ && $e->expr->items) {
                foreach ($e->expr->items as $item) {
                    if (!$item || $item->byRef || $item->unpack || !$item->key instanceof S\String_ ||
                        !in_array($item->key->value,['HOME','USER'],true) || !called($item->value,['getenv'])) continue 2;
                    [$key] = argsOf($item->value,1);
                    if (!$key instanceof S\String_ || $item->key->value!==$key->value) continue 2;
                }
                $locals[$e->var->name] = $i;
            }
            if (!called($e,['afterEach']) || count($e->args)!==1 ||
                !($fn=$e->args[0]->value ?? null) instanceof E\Closure || !$fn->stmts ||
                count($fn->uses)!==1 || $fn->uses[0]->byRef) continue;
            $name = $fn->uses[0]->var->name;
            if (!isset($locals[$name])) continue;
            $others = $tree;
            unset($others[$i],$others[$locals[$name]]);
            if ((new PhpParser\NodeFinder)->findFirst($others,static fn($n)=>$n instanceof E\Variable && $n->name===$name)) continue;
            $hook = clone $fn;
            $hook->uses = [];
            $hook->stmts[0] = clone $hook->stmts[0];
            $hook->stmts[0]->setAttribute('environmentSnapshot',$tree[$locals[$name]]->expr);
            $call = clone $e;
            $call->args[0] = clone $e->args[0];
            $call->args[0]->value = $hook;
            $tree[$i] = new T\Expression($call,$stmt->getAttributes());
            unset($tree[$locals[$name]],$locals[$name]);
        }
        return array_values($tree);
    }

    // A runtime provider registers either a skip diagnostic or a loop of
    // cases. Keep both declarations and evaluate the guards in Rust.
    private function runtimeRows(array $tree): array
    {
        if (count($tree)<2) return $tree;
        [$init,$choice]=array_slice($tree,-2);
        if (!$init instanceof T\Expression || !$init->expr instanceof E\Assign ||
            !($rows=$init->expr->var) instanceof E\Variable || !is_string($rows->name) ||
            !$init->expr->expr instanceof E\FuncCall || $init->expr->expr->args ||
            !$choice instanceof T\If_ || $choice->elseifs || !$choice->else ||
            count($choice->stmts)!==1 || count($choice->else->stmts)!==1 ||
            !$choice->cond instanceof E\BinaryOp\Identical || !$choice->cond->left instanceof E\Variable ||
            $choice->cond->left->name!==$rows->name || !$choice->cond->right instanceof E\Array_ ||
            $choice->cond->right->items || !($loop=$choice->else->stmts[0]) instanceof T\Foreach_ ||
            $loop->byRef || !$loop->expr instanceof E\Variable || $loop->expr->name!==$rows->name ||
            !$loop->keyVar instanceof E\Variable || !$loop->valueVar instanceof E\Variable ||
            count($loop->stmts)!==1 || !($empty=$choice->stmts[0]) instanceof T\Expression ||
            !($entry=$loop->stmts[0]) instanceof T\Expression || !called($empty->expr,['test','it']) ||
            !called($entry->expr,['test','it'])) return $tree;
        [$label,$fallback]=argsOf($empty->expr,2);
        [$title,$body]=argsOf($entry->expr,2);
        if (!$fallback instanceof E\Closure || !$body instanceof E\Closure ||
            $fallback->uses || $fallback->params || $body->params || count($body->uses)!==1 ||
            $body->uses[0]->byRef || $body->uses[0]->var->name!==$loop->valueVar->name ||
            !$title instanceof S\InterpolatedString || count($title->parts)!==2 ||
            !$title->parts[1] instanceof E\Variable || $title->parts[1]->name!==$loop->keyVar->name ||
            !($last=end($fallback->stmts)) instanceof T\Expression || !$last->expr instanceof E\MethodCall ||
            !$last->expr->name instanceof Identifier || (string)$last->expr->name!=='markTestSkipped') return $tree;
        $skip=static fn($msg)=>new T\Expression(new E\MethodCall(new E\Variable('this'),'markTestSkipped',
            [new PhpParser\Node\Arg(new S\String_($msg))]));
        $fallback->stmts=[$init,new T\If_(new E\BooleanNot($choice->cond),['stmts'=>[$skip('Provider returned rows')]]),...$fallback->stmts];
        $empty->expr->setAttribute('skipDiagnostic',true);
        $entry->expr->args[0]->value=new S\String_($title->parts[0]->value.'{'.$loop->keyVar->name.'}');
        $body->uses=[];
        $iteration=clone $loop;
        $iteration->stmts=$body->stmts;
        $body->stmts=[$init,new T\If_($choice->cond,['stmts'=>[$skip('No provider rows registered')]]),$iteration];
        return [...array_slice($tree,0,-2),$empty,$entry];
    }

    // Keep one inventoried declaration per test in a group loop. Expand
    // all tuple rows transactionally when the test itself is compiled.
    private function registrationGroups(array $tree): array
    {
        // A helper returning a generated CSV path must keep all writes private.
        foreach ($tree as $fn) {
            if (!$fn instanceof T\Function_ || count($fn->stmts)!==3 ||
                !($set=$fn->stmts[0]) instanceof T\Expression || !$set->expr instanceof E\Assign ||
                !$set->expr->var instanceof E\Variable || !called($set->expr->expr,['storage_path']) ||
                !($guard=$fn->stmts[1]) instanceof T\If_ || count($guard->stmts)!==1 ||
                !called($guard->stmts[0]->expr ?? null,['mkdir']) || !$fn->stmts[2] instanceof T\Return_ ||
                !($path=$fn->stmts[2]->expr) instanceof E\BinaryOp\Concat || !$path->right instanceof S\String_ ||
                $path->right->value!=='.csv') continue;
            while ($path instanceof E\BinaryOp\Concat) $path=$path->left;
            if ($path instanceof E\Variable && $path->name===$set->expr->var->name)
                $set->expr->expr->setAttribute('reportOutput',true);
        }
        $providers = [];
        foreach ($tree as $fn) {
            if ($fn instanceof T\Function_ && !$fn->params && !$fn->byRef && !$fn->attrGroups &&
                $fn->returnType instanceof Identifier && (string)$fn->returnType==='array' &&
                count($fn->stmts)===1 && $fn->stmts[0] instanceof T\Return_ &&
                $fn->stmts[0]->expr instanceof E\Array_) $providers[(string)$fn->name]=$fn->stmts[0]->expr;
        }
        $tables = $result = [];
        foreach ($tree as $statement) {
            if ($statement instanceof T\Expression && $statement->expr instanceof E\Assign &&
                $statement->expr->var instanceof E\Variable && is_string($statement->expr->var->name)) {
                $value=$statement->expr->expr;
                if (called($value,['array_map']) && count($value->args)===2 &&
                    ($map=$value->args[0]->value ?? null) instanceof E\Closure && !$map->uses && !$map->byRef &&
                    count($map->params)===1 && !$map->params[0]->byRef && count($map->stmts)===1 &&
                    $map->stmts[0] instanceof T\Return_ && $map->stmts[0]->expr instanceof E\Array_ &&
                    ($key=$value->args[1]->value ?? null) instanceof E\Variable && is_string($key->name) &&
                    ($input=$tables[$key->name] ?? null) instanceof E\Array_ && $this->constantValue($input) &&
                    !(new PhpParser\NodeFinder)->findFirst($map->stmts,
                        static fn($n)=>($n instanceof E\FuncCall && !called($n,['round'])) ||
                            $n instanceof E\MethodCall || $n instanceof E\StaticCall || $n instanceof E\New_ ||
                            ($n instanceof E\Variable && $n->name!==$map->params[0]->var->name))) {
                    argsOf($value,2);
                    $value=clone $value;
                    $value->args[1]=new PhpParser\Node\Arg($input);
                    $value->setAttribute('mappedTable',true);
                    $statement=clone $statement;
                    $statement->expr=clone $statement->expr;
                    $statement->expr->expr=$value;
                }
                if (called($value,['array_merge']) && count($value->args)===2 &&
                    ($source=$value->args[0]->value ?? null) instanceof E\Variable && is_string($source->name) &&
                    ($left=$tables[$source->name] ?? null) instanceof E\Array_ &&
                    ($right=$value->args[1]->value ?? null) instanceof E\Array_ &&
                    $this->constantValue($left) && $this->constantValue($right)) {
                    argsOf($value,2);
                    $items=[];
                    foreach ([...$left->items,...$right->items] as $entry) {
                        if (!$entry->key || $entry->key instanceof S\Int_) $items[]=new PhpParser\Node\ArrayItem($entry->value);
                        elseif ($entry->key instanceof S\String_ && !is_numeric($entry->key->value)) $items[$entry->key->value]=$entry;
                        else throw new DomainException('nonliteral merged fixture key');
                    }
                    $value=$statement->expr->expr=new E\Array_(array_values($items),$value->getAttributes());
                }
                if ($value instanceof E\StaticCall && $value->class instanceof Name &&
                    $value->name instanceof Identifier && (string)$value->name==='modelClassesUnder' &&
                    count($value->args)===1 && ($path=$value->args[0]->value ?? null) instanceof E\BinaryOp\Concat &&
                    $path->right instanceof S\String_ && $path->right->value==='/app/Models' &&
                    called($path->left,['dirname']) && count($path->left->args)===2) {
                    [$dir,$depth]=argsOf($path->left,2);
                    if ($dir instanceof S\String_ && $dir->getAttribute('sourceDirectory') &&
                        $depth instanceof S\Int_ && $depth->value>0 && $depth->value<=12 &&
                        basename(dirname($dir->value,$depth->value-1))==='tests') {
                        $value->setAttribute('modelRegistration',true);
                        $value->args[0]->value=new E\FuncCall(new Name('app_path'),[new PhpParser\Node\Arg(new S\String_('Models'))]);
                    }
                }
                if (called($value,['array_values']) && count($value->args)===1 &&
                    ($filter=$value->args[0]->value ?? null) instanceof E && called($filter,['array_filter']) &&
                    count($filter->args)===2 && ($source=$filter->args[0]->value ?? null) instanceof E\Variable &&
                    is_string($source->name) && isset($tables[$source->name]) &&
                    $tables[$source->name]->getAttribute('modelRegistration')===true &&
                    ($fn=$filter->args[1]->value ?? null) instanceof E\ArrowFunction && count($fn->params)===1 &&
                    called($fn->expr,['is_subclass_of']) && count($fn->expr->args)===2 &&
                    $fn->expr->args[0]->value instanceof E\Variable && $fn->expr->args[0]->value->name===$fn->params[0]->var->name &&
                    $fn->expr->args[1]->value instanceof E\ClassConstFetch)
                    $value->setAttribute('modelRegistration',$source->name);
                $tables[$statement->expr->var->name] = $statement->expr->expr;
            }
            if ($statement instanceof T\Foreach_ && count($statement->stmts)===1 &&
                ($inner=$statement->stmts[0]) instanceof T\Foreach_ && count($inner->stmts)===1 &&
                ($child=$inner->stmts[0]) instanceof T\Expression && called($child->expr,['test','it'])) {
                [$title,$body] = argsOf($child->expr,2);
                must($title instanceof S\InterpolatedString && $body instanceof E\Closure,$child,'nested registration');
                $rows = [[]];
                $keys = [];
                foreach ([$statement,$inner] as $loop) {
                    must(!$loop->byRef && $loop->keyVar instanceof E\Variable && is_string($loop->keyVar->name) &&
                        $loop->expr instanceof E\FuncCall && $loop->expr->name instanceof Name &&
                        $loop->expr->name->isUnqualified() && !$loop->expr->args &&
                        ($table=$providers[(string)$loop->expr->name] ?? null) && $table->items &&
                        count($table->items)*count($rows)<=1024,$loop,'literal registration provider');
                    $keys[] = $key = $loop->keyVar->name;
                    $next = [];
                    foreach ($rows as $values) {
                        $seen = [];
                        foreach ($table->items as $item) {
                            must($item && !$item->unpack && !$item->byRef && $item->key instanceof S\String_ &&
                                !is_numeric($item->key->value) && !isset($seen[$item->key->value]) &&
                                !isset($values[$key]) && $key!=='this',$loop,'registration key');
                            $seen[$item->key->value] = true;
                            $row = $values + [$key=>$item->key];
                            $target = $loop->valueVar;
                            if ($target instanceof E\List_) {
                                must($item->value instanceof E\Array_ && $this->constantValue($item->value) &&
                                    count($target->items)===count($item->value->items),$loop,'registration tuple');
                                foreach ($target->items as $i=>$col) {
                                    must($col && !$col->key && !$col->byRef && !$item->value->items[$i]->key &&
                                        $col->value instanceof E\Variable && is_string($name=$col->value->name) &&
                                        $name!=='this' && !isset($row[$name]),$loop,'registration column');
                                    $row[$name]=$item->value->items[$i]->value;
                                }
                            } else {
                                must($target instanceof E\Variable && is_string($target->name) && $target->name!=='this' &&
                                    !isset($row[$target->name]) && ($item->value instanceof E\ArrowFunction ||
                                    ($item->value instanceof E\Closure && !$item->value->uses)),$loop,'registration callback');
                                $row[$target->name]=$item->value;
                            }
                            $next[]=$row;
                        }
                    }
                    $rows=$next;
                }
                $labels=[];
                foreach ($rows as $row) {
                    $label='';
                    foreach ($title->parts as $part) {
                        if ($part instanceof PhpParser\Node\InterpolatedStringPart) $label.=$part->value;
                        else {
                            must($part instanceof E\Variable && in_array($part->name,$keys,true),$title,'registration title');
                            $label.=$row[$part->name]->value;
                        }
                    }
                    must(!isset($labels[$label]),$title,'duplicate registration label');
                    $labels[$label]=$row;
                }
                $copy=clone $child;
                $copy->expr=clone $child->expr;
                $copy->expr->setAttribute('namedRows',$labels);
                $result[]=$copy;
                continue;
            }
            if (!$statement instanceof T\Foreach_ || $statement->byRef ||
                !$statement->expr instanceof E\Variable || !is_string($statement->expr->name) ||
                !(($table=$tables[$statement->expr->name] ?? null) instanceof E\Array_) ||
                !$statement->keyVar instanceof E\Variable || !is_string($statement->keyVar->name) ||
                !$statement->valueVar instanceof E\List_ || count($statement->stmts)!==1 ||
                !$statement->stmts[0] instanceof T\Expression || !called($statement->stmts[0]->expr,['describe'])) {
                $result[] = $statement;
                continue;
            }
            [$title,$group] = argsOf($statement->stmts[0]->expr,2);
            must($title instanceof S\InterpolatedString && $group instanceof E\Closure && !$group->params &&
                !$group->byRef && !$group->attrGroups && pestVoid($group) && $table->items &&
                $this->constantValue($table),$statement,'dynamic registration group');
            $key = $statement->keyVar->name;
            $names = [];
            foreach ($statement->valueVar->items as $item) {
                must($item && !$item->byRef && !$item->key && $item->value instanceof E\Variable &&
                    is_string($item->value->name) && !in_array($item->value->name,[$key,'this',...$names],true),
                    $statement,'registration tuple');
                $names[] = $item->value->name;
            }
            $captures = [];
            foreach ($group->uses as $use) {
                must(!$use->byRef,$use,'shared group capture');
                $captures[] = $use->var->name;
            }
            $rows = $labels = [];
            foreach ($table->items as $item) {
                must($item->key instanceof S\String_ && !is_numeric($item->key->value) &&
                    $item->value instanceof E\Array_ && count($item->value->items)===count($names),
                    $statement,'registration row');
                $label = '';
                foreach ($title->parts as $part) {
                    if ($part instanceof PhpParser\Node\InterpolatedStringPart) $label .= $part->value;
                    else {
                        must($part instanceof E\Variable && $part->name===$key,$title,'registration group title');
                        $label .= $item->key->value;
                    }
                }
                must(!isset($labels[$label]),$title,'duplicate group');
                $labels[$label] = true;
                $values = [$key=>$item->key];
                foreach ($item->value->items as $i=>$cell) {
                    must(!$cell->key,$statement,'keyed registration tuple');
                    $values[$names[$i]] = $cell->value;
                }
                $rows[] = [$label,$values];
            }
            foreach ($group->stmts as $child) {
                if ($child instanceof T\Nop) continue;
                must($child instanceof T\Expression && called($child->expr,['it','test']),$child,'registration group child');
                [, $body] = argsOf($child->expr,2);
                must($body instanceof E\Closure,$child,'registration group body');
                foreach ($body->uses as $use) must(in_array($use->var->name,$captures,true),$use,'missing group capture');
                $copy = clone $child;
                $copy->expr = clone $child->expr;
                $copy->expr->setAttribute('groupRows',$rows);
                $result[] = $copy;
            }
        }
        return $result;
    }

    private int $statementDepth = 0;

    private function caseStatement(T $stmt): void
    {
        // Not inside of a block, after which the rest of the test would have the other page.
        if ($this->browser && !$this->statementDepth) array_push($this->lines,...$this->browser->focus($stmt));
        ++$this->statementDepth;
        $isOrdered = $this->isOrdered;
        $this->isOrdered = $stmt instanceof T\Expression && $this->browser && $this->mayInline($stmt->expr) ? true : null;
        try { $this->writeStatement($stmt); } finally { $this->isOrdered = $isOrdered; --$this->statementDepth; }
    }

    private function writeStatement(T $stmt): void
    {
        if ($this->setsUp($stmt)) return;
        if (!$stmt->getAttribute('plainPage') && ($stmt=$this->pageStatement($stmt))===null) return;
        if ($stmt instanceof T\If_ && $this->browser?->omitNullAction($stmt,$this->variables)) return;
        // A runtime guard can skip this row only. Keep the condition and
        // message inside the case, including any calls to the PHP service.
        if ($this->browser && $stmt instanceof T\If_ && !$stmt->else && !$stmt->elseifs &&
            count($stmt->stmts)===1 && $stmt->stmts[0] instanceof T\Expression &&
            browserContextCall($skip=$stmt->stmts[0]->expr) && (string)$skip->name==='markTestSkipped') {
            $this->browser->runtimeSkip=true;
            $this->lines[]='if ('.$this->block($stmt->cond).').truthy() {';
            $this->skipCase($skip->args ? argsOf($skip,1)[0] : null);
            $this->lines[]='}';
            return;
        }
        if ($this->browser && $stmt instanceof T\Expression) {
            $expr=$stmt->expr;
            $target=$expr instanceof E\Assign ? $expr->var : null;
            if ($poll=$this->browser->poll($target ? $expr->expr : $expr)) {
                [$probe,$label,$timeout,$interval,$step,$prefix]=$poll;
                if ($prefix) {
                    $receiver=new E\Variable('@poll:'.count($this->lines));
                    $this->caseStatement(new T\Expression(new E\Assign($receiver,$prefix)));
                }
                must(!$target || ($target instanceof E\Variable && is_string($target->name) && $target->name!=='this'),
                    $expr,'expected probe variable');
                $local='_poll_'.count($this->lines);
                $this->lines[]='let '.$local.' = {';
                $callback=null;
                $textProbe=$probe instanceof E\Closure ? $this->browser->capturedTextProbe($probe) : null;
                if (!$textProbe && $probe instanceof E\Closure) {
                    $start=count($this->lines);
                    $callback=$this->callback($probe);
                    must(!str_contains(implode("\n",array_slice($this->lines,$start)),'.await'),
                        $probe,'asynchronous closure in backend poll');
                }
                $title=$this->value($label);
                $this->lines[]='let Text(label)='.$title.' else { return Err("expected backend poll label".into()); };';
                $this->lines[]='let deadline = std::time::Instant::now() + std::time::Duration::from_millis('.$timeout.');';
                $this->lines[]='loop {';
                $vars=$this->variables;
                if ($step) $this->value($step);
                if ($textProbe) {
                    [$read,$needle]=$textProbe;
                    $this->lines[]='let sample = '.$this->value($read).';';
                    $this->lines[]='if !matches!(&sample, Text(_)) { return Err("expected page text".into()); }';
                    $result='if sample.check("toContain", &'.$this->value($needle).')? { sample } else { Null }';
                } else {
                    $result=$callback===null ? $this->value($probe->expr)
                        : $this->invoke('$args[0]()',[$callback.'.clone()']);
                }
                must($this->variables===$vars,$probe,'mutable backend probe');
                $this->lines[]='let observed = '.$result.';';
                $this->lines[]='if !matches!(observed, Null | Bool(false)) { break observed; }';
                $this->lines[]='tokio::time::sleep(std::time::Duration::from_millis('.$interval.')).await;';
                $this->lines[]='assert!(std::time::Instant::now() < deadline, "backend timed out: {}", String::from_utf8_lossy(&label));';
                $this->lines[]='} };';
                if ($target) $this->assignLocal($target->name,$local);
                return;
            }
            $setup=$stmt->expr;
            if ($setup instanceof E\StaticCall && $setup->class instanceof Name &&
                $setup->name instanceof Identifier && (string)$setup->name==='define' && !$this->browser->served &&
                $this->name($setup->class)==='\Laravel\Pennant\Feature') {
                [$feature,$resolver]=argsOf($setup,2);
                must(!$this->browser->visited() && $feature instanceof E\ClassConstFetch &&
                    $feature->class instanceof Name && $feature->name instanceof Identifier &&
                    (string)$feature->name==='class' && $resolver instanceof E\ArrowFunction &&
                    !$resolver->params && !$resolver->byRef && (!$resolver->returnType ||
                        ($resolver->returnType instanceof Identifier && (string)$resolver->returnType==='bool')) &&
                    $resolver->expr instanceof E\ConstFetch &&
                    in_array(strtolower((string)$resolver->expr->name),['true','false'],true),
                    $setup,'expected constant browser feature before visit');
                $this->invoke('browserFeature($args[0], $args[1])',[
                    $this->value($feature),$this->value($resolver->expr),
                ]);
                return;
            }
            if ($this->browser->fake($stmt->expr)) {
                if ($this->name($stmt->expr->class)==='\\Illuminate\\Support\\Facades\\Notification') {
                    $this->invoke('browserNotifications()',[]);
                    return;
                }
                if ($stmt->expr->args && in_array($this->name($stmt->expr->class),['\\Illuminate\\Support\\Facades\\Http','\\Http'],true)) {
                    $this->browserResponses($stmt->expr);
                    return;
                }
                // Compile the service-side setup in source order. A case that
                // only uses the HTTP bridge can omit the CLI calls entirely.
                $start = count($this->lines);
                if ($this->name($stmt->expr->class)==='\\Illuminate\\Support\\Facades\\Storage') {
                    $this->call('browserDisk',$stmt->expr);
                } else {
                    $this->value($stmt->expr);
                }
                $this->browser->rememberSetup(array_slice($this->lines,$start));
                return;
            }
            // A chained action may read a model after a visit or click.
            // Emit those service calls exactly at the argument's position.
            $argument = function (E $input, array &$out): string {
                $start = count($this->lines);
                if ($input->hasAttribute('pageExpectation')) {
                    $this->statement(new T\Expression($input));
                    $value='';
                } else {
                    $value=$this->value($input);
                }
                array_push($out,...array_splice($this->lines,$start));
                return $value;
            };
            $action = $this->browser->action($stmt->expr,$argument,$this->variables);
            if ($action!==null) {
                [$lines,$checks] = $action;
                array_push($this->lines,...$lines);
                $this->checks+=$action['embedded'] ?? 0;
                if (isset($action['role'])) $this->compileRole(...$action['role']);
                if (isset($action['dialog'])) $this->assignLocal(...$action['dialog']);
                if ($checks) $this->recordCheck($checks);
                return;
            }
        }
        $this->statement($stmt);
    }

    private ?PhpParser\Node $caseBody = null; // the closure of the test

    // The scalar type of a parameter of the test, which its data set fills.
    private function parameterType(E\Variable $variable): ?string
    {
        if ($this->caseBody instanceof PhpParser\Node\FunctionLike) foreach ($this->caseBody->getParams() as $param)
            if ($param->var->name===$variable->name) return $param->type instanceof Identifier ? (string)$param->type : null;
        return null;
    }

    // A PHPUnit invocation rule counts even when it is the body's only check.
    private function expectations(): string
    {
        if ($this->testingApi) $this->context = true;
        return $this->invoke('mockExpectations()',[]);
    }

    private function compileCase($x, array $parents, array $locals, array $hooks, array $cleanup, string $i, ?string $dataset, array $params, ?array $exception): array
    {
        must(called($x,['it','test']),$x,'modifier or dataset');
        [$title,$body] = argsOf($x,2);
        $this->caseBody = $body;
        $this->inlineTables = $this->tableChoices = $this->inlineClosures = $this->pageAliases = $this->pageDrivers = $this->pageObjects = $this->knownNull = $this->inlinedMethods = [];
        $this->pageReturn = $this->returnedPage = null;
        $this->ownScope = $body instanceof PhpParser\Node\FunctionLike ? $body : null;
        $label = $this->caseName = $this->caseLabel($x,$parents,$dataset);
        // A single bound closure may return all positional arguments.
        // Evaluate it exactly once after setup (it can reference $this).
        $this->fixtureLiterals = $this->literalMethods = [];
        if ($body instanceof E\Closure && $body->params) {
            $last = $body->params[array_key_last($body->params)];
            if ($last->variadic && count($params)>=count($body->params)-1) {
                $variadic = array_splice($params,count($body->params)-1);
                $params[] = new E\Array_(array_map(static fn($v)=>new PhpParser\Node\ArrayItem($v),$variadic));
            }
            // User-defined PHP closures accept surplus positional arguments.
            // Retain the full dataset label and discard only inert, unused values.
            if ($body->params && count($params)>count($body->params)) {
                foreach (array_splice($params,count($body->params)) as $extra) {
                    must($this->literalValue($extra) ||
                        ($extra instanceof E\ArrowFunction && $extra->params && !$extra->byRef && !$extra->attrGroups),
                        $extra,'nonliteral extra dataset argument');
                }
            }
            while (count($params)<count($body->params) && ($default=$body->params[count($params)]->default)) {
                must($this->constantValue($default),$default,'constant dataset default');
                $params[] = $default;
            }
        }
        $tuple = $body instanceof E\Closure && count($body->params)>1 && count($params)===1 &&
            ($params[0] instanceof E\ArrowFunction || $params[0] instanceof E\Closure) &&
            !$params[0]->params && ($body->params[0]->type instanceof Identifier || $body->params[0]->type instanceof Name) && !in_array((string)$body->params[0]->type,['Closure','callable'],true);
        must($body instanceof E\Closure && ($tuple || count($body->params) >= count($params)) && !$body->byRef &&
            !$body->attrGroups && pestVoid($body),$x,'closure or dataset');
        $this->references = $this->variables = $this->lines = [];
        $this->rustNames = $this->resultHints = $this->responseVariables = $this->componentVariables = [];
        $this->usesHelperCells = false;
        $this->testingLinks = $this->fakeDisk = $this->privateTemp = $this->hasTemporaryFile = false;
        $this->subjects = $this->checks = $this->calls = 0;
        $this->context = false;
        $this->freshApplication = false;
        $projectChecks = 0;
        $this->inFolders = false;
        if ($this->browser) {
            must($exception===null,$x,'browser exception modifier');
            if ($this->browser->portable && $this->browser->served) [$hooks,$cleanup] = $this->withFolderHooks($hooks,$cleanup);
            if ($this->browser->served) {
                $this->ownScope = $body = rewrittenForPage($body);
                $this->ownPages([$body,...array_merge(...$hooks)]);
            }
            [$hooks,$body,$cleanup] = $this->browser->begin($hooks,$body,$cleanup);
            $body=$this->browserForwarders($body,$locals);
            if ($this->browser->served) {
                $this->folderHooks();
                // Without PHP the application is already on the origin that the page opens.
                if (!$this->browser->portable) $this->lines[] = $this->browser->serve($this->invoke('caseServer()',[]));
            }
            $projectChecks = count($this->lines);
        }
        if ($dir = $this->fixtureOutputDirectory($cleanup)) {
            $this->privateTemp = $this->hasTemporaryFile = true;
            $this->invoke('TemporaryFiles::fixtureRoot($args[0])',[$this->value(new S\String_($dir))]);
        }
        // Tests that copy an application resource need a writable private
        // resources tree before the destination is resolved by resource_path().
        $resources=[];
        foreach ((new PhpParser\NodeFinder)->findInstanceOf($body->stmts,E\FuncCall::class) as $copy) {
            if (!called($copy,['copy']) || !called($from=$copy->args[0]->value ?? null,['resource_path'])) continue;
            $resource=$from->args[0]->value ?? null;
            if ($resource instanceof S\String_) $resources[]=$resource->value;
        }
        if ($resources) {
            $this->privateTemp=$this->hasTemporaryFile=true;
            $inputs=array_map(fn($path)=>$this->value(new S\String_($path)),array_unique($resources));
            $this->invoke('TemporaryFiles::resourceRoot($args)',array_values($inputs));
        }
        if ($this->doubleLoader) $this->invoke($this->doubleLoader.'()',[]);
        if ($this->browserPage && getenv('LARAVEL_TEST_BROWSER_SERVER')==='case') $this->folderHooks();
        // A test without PHP has their code as its own.
        if (!$this->browser?->portable) foreach ($this->required as $class) {
            $this->context = true;
            $this->invoke('requireContext('.$this->name($class).'::class)',[]);
        }
        $this->reflectionWrappers=[];
        $this->forwardOutputs=[];
        $this->callbackOutputs=$this->fixtureReceivers=[];
        $this->tries=0;
        foreach ($hooks as $hook) {
            $hook = $this->testStatements($this->hookAliases($hook),setup:true);
            $this->prepareReferences($hook);
            foreach ($hook as $stmt) {
                if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\Assign ||
                    !($key=$this->callbackKey($stmt->expr->var)) || !($fn=$stmt->expr->expr) instanceof E\Closure ||
                    count($fn->params)!==3 || !in_array(count($fn->stmts),[2,3],true) || !$fn->params[0]->type instanceof Name ||
                    !str_starts_with($this->name($fn->params[0]->type,true),'\\App\\')) continue;
                [$obj,$method,$list]=array_map(fn($p)=>'$'.$p->var->name,$fn->params);
                $new=$fn->stmts[0]->expr->expr ?? null;
                if (!$new instanceof E\New_ || !$new->class instanceof Name || $this->name($new->class,true)!=='\ReflectionMethod') continue;
                $printer=new PhpParser\PrettyPrinter\Standard;
                if ($printer->prettyPrint($fn->stmts)===$method.' = new '.$new->class.'('.$obj.', '.$method.");\n".
                    (count($fn->stmts)===3 ? $method."->setAccessible(true);\n" : '').'return '.$method.'->invokeArgs('.$obj.', '.$list.');')
                    $this->reflectionWrappers[$key]=true;
            }
            foreach ($hook as $stmt) {
                if (($marker=$this->sourceMarker($stmt))!==null) $this->lines[] = $marker;
                $this->hookStatement($stmt);
            }
            $this->browser?->scope();
            $this->callbackOutputs=array_filter($this->callbackOutputs,static fn($key)=>str_starts_with($key,'this->'),ARRAY_FILTER_USE_KEY);
            $this->variables = [];
        }
        $this->references = [];
        $preflight=[];
        foreach ($x->getAttribute('skipPredicate',[]) as $skip) {
            if ($skip[0]->getAttribute('localHealth')) {
                must($skip[1] instanceof S\String_,$skip[1],'health check skip reason');
                $preflight[]='if local_store_unavailable() { skip_case(text('.quoteRs($skip[1]->value).'))?; }';
                continue;
            }
            if ($skip[0] instanceof E\BooleanNot && $skip[0]->expr instanceof E\Variable &&
                isset($locals[$skip[0]->expr->name])) $this->statement($locals[$skip[0]->expr->name]);
            $test = $this->value($skip[0]);
            // Arrow predicates are already reduced to their expression. A normal
            // closure must run too: the closure object itself is always truthy.
            if ($skip[0] instanceof E\Closure) $test=$this->invoke('asClosure($args[0])()',[$test]);
            $this->lines[] = 'if ('.$test.').truthy() {';
            $this->skipCase($skip[1]);
            $this->lines[] = '}';
        }
        $setupEnd = count($this->lines);
        foreach ($body->stmts as $line) {
            if (!$line instanceof T\Expression || !$line->expr instanceof E\Assign ||
                !$line->expr->expr instanceof E\Array_) continue;
            foreach ($line->expr->expr->items as $item) {
                if ($item && $item->key instanceof S\String_ && called($item->value,['getenv']) &&
                    ($key=$item->value->args[0]->value ?? null) instanceof S\String_ && $key->value===$item->key->value)
                    $key->setAttribute('restoreOnly',true);
            }
        }
        $legacy=$jobs=$revisions=[];
        foreach ($body->stmts as $line) {
            if (!$line instanceof T\Expression || !($assign=$line->expr) instanceof E\Assign ||
                !$assign->var instanceof E\Variable || !is_string($variable=$assign->var->name)) continue;
            $value=$assign->expr;
            unset($jobs[$variable],$revisions[$variable],$legacy[$variable]);
            if (called($value,['sprintf']) && count($value->args)===5 && ($format=$value->args[0]->value) instanceof S\String_ &&
                preg_match('~^O:%d:"%s":1:\{s:\d+:"[A-Za-z_]\w*";s:%d:"%s";\}$~D',$format->value) &&
                ($job=$value->args[2]->value) instanceof E\ClassConstFetch && $job->class instanceof Name &&
                $job->name instanceof Identifier && (string)$job->name==='class' &&
                str_starts_with($this->name($job->class,true),'\\App\\Jobs\\')) $legacy[$variable]=$job;
            if (called($value,['unserialize']) && ($payload=$value->args[0]->value ?? null) instanceof E\Variable &&
                is_string($payload->name) && isset($legacy[$payload->name])) $payload->setAttribute('legacyJob',$legacy[$payload->name]);
            if ($value instanceof E\MethodCall && $value->name instanceof Identifier && (string)$value->name==='xlsx') {
                foreach ($body->stmts as $candidate) {
                    if ($candidate instanceof T\Expression && called($candidate->expr,['unlink']) &&
                        ($file=$candidate->expr->args[0]->value ?? null) instanceof E\Variable &&
                        $file->name===$variable && $file->getStartLine()>$line->getStartLine()) $file->setAttribute('exportPath',true);
                }
            }
            if (called($value,['serialize']) && ($new=$value->args[0]->value ?? null) instanceof E\New_ &&
                $new->class instanceof Name && str_starts_with($this->name($new->class,true),'\\App\\Jobs\\'))
                $jobs[$variable]=true;
            if (called($value,['preg_replace_callback']) && ($source=$value->args[2]->value ?? null) instanceof E\Variable &&
                is_string($source->name) && isset($jobs[$source->name])) $revisions[$variable]=true;
            if (called($value,['unserialize']) && ($payload=$value->args[0]->value ?? null) instanceof E\Variable &&
                is_string($payload->name) && isset($revisions[$payload->name])) $payload->setAttribute('jobRevision',true);
        }
        $setupChecks = $this->checks;
        // Retain the exact boundary before dataset evaluation. Only a batch
        // can reuse a helper across cases in the same source file.
        $setupLines = str_starts_with($i,'f') ? $this->lines : [];
        $this->lines[] = 'let _setup_checks = body_starts(&_checks);';
        if ($tuple) {
            $result = $this->invoke('asClosure($args[0])()',[$this->callback($params[0])]);
            $this->lines[] = 'let _args = '.$result.';';
            $this->lines[] = 'assert!(_args.check("toHaveCount",&Int('.count($body->params).'))?);';
        }
        $providerRows = [];
        if ($known = $x->getAttribute('pestRow')) {
            $this->context = true;
            [$rowTest,$rowLabel,$rowCount,$rowBytes] = $known;
            $argument = $rowBytes===null ? var_export($rowLabel,true) : 'hex2bin('.var_export($rowBytes,true).')';
            $known = $this->invoke('\\PestRustUnit\\Suite::row('.var_export($rowTest,true).','.$argument.','.$rowCount.')',[]);
        }
        foreach ($body->params as $j=>$param) {
            $type = $param->type;
            if ($known) {
                must(!$param->byRef && !$param->variadic && !$param->attrGroups,$param,'computed dataset parameter');
                if ($param->default) must($this->constantValue($param->default),$param,'constant dataset default');
                $given = $param->default ? $this->invoke('(array_key_exists('.$j.',$args[0]) ? $args[0]['.$j.'] : $args[1])',[$known.'.clone()',$this->value($param->default)])
                    : $this->invoke('$args[0]['.$j.']',[$known.'.clone()']);
                $resolved = $this->checkedType($type,$given);
                $this->variables[$param->var->name] = '_dataset_'.$j;
                $this->lines[] = 'let _dataset_'.$j.' = '.$resolved.';';
                continue;
            }
            if ($tuple) {
                must(!$param->byRef && !$param->variadic && !$param->attrGroups,$param,'bound dataset parameter');
                $resolved = $this->checkedType($type,'_args.get(&Int('.$j.'))?');
                $this->variables[$param->var->name] = '_dataset_'.$j;
                $this->lines[] = 'let _dataset_'.$j.' = '.$resolved.';';
                continue;
            }
            $value = $params[$j] ?? $param->default;
            must($value && (isset($params[$j]) || $this->constantValue($value)),$param,'missing dataset argument');
            if ($cell = $value->getAttribute('providerCell')) {
                must(!$param->byRef && !$param->variadic && !$param->attrGroups,$param,'provider parameter');
                [$class,$method,$hash,$key,$size,$position] = $cell;
                $id = serialize([$class,$method,$key]);
                $row = $providerRows[$id] ??= $this->invoke('fixtureRow('.implode(',',
                    array_map(static fn($v)=>var_export($v,true),[$class,$method,$hash,$key,$size])).')',[]);
                $resolved = $this->checkedType($type,$row.'.get(&Int('.$position.'))?');
                $this->variables[$param->var->name] = '_dataset_'.$j;
                $this->lines[] = 'let _dataset_'.$j.' = '.$resolved.';';
                continue;
            }
            if ($param->variadic) {
                must(!$param->byRef && !$param->attrGroups && $value instanceof E\Array_,$param,'variadic dataset');
                $entries = [];
                foreach ($value->items as $index=>$item) {
                    $element = $this->checkedType($type,$this->value($item->value));
                    $entries[] = "(Int($index), $element)";
                }
                $this->variables[$param->var->name] = '_dataset_'.$j;
                $this->lines[] = 'let _dataset_'.$j.' = Array(vec!['.implode(',',$entries).']);';
                continue;
            }
            if ($value instanceof S\String_) $this->fixtureLiterals['_dataset_'.$j] = $this->literalMethods['_dataset_'.$j] = $value->value;
            if ($value instanceof E\ArrowFunction || $value instanceof E\Closure) {
                must(!$param->byRef && !$param->variadic && !$param->attrGroups &&
                    ($type instanceof Name || $type instanceof PhpParser\Node\NullableType ||
                    ($type instanceof PhpParser\Node\UnionType && !array_filter($type->types,fn($t)=>
                        !$t instanceof Name || $this->name($t,true)==='\\Closure')) || ($type instanceof Identifier &&
                    in_array((string)$type,['string','int','bool','float','array','callable','mixed'],true))),
                    $param,'ambiguous bound dataset parameter');
                // Dataset closures are created outside the test's parameter scope.
                $saved = $this->variables;
                $this->variables = [];
                $plain = $type instanceof PhpParser\Node\NullableType ? $type->type : $type;
                if (($plain instanceof Name && $this->name($plain,true)==='\\Closure') ||
                    ($type instanceof Identifier && ((string)$type==='callable' ||
                        ((string)$type==='mixed' && count($params)>1)))) {
                    $bound = $this->callback($value,ignoreExpectationResult:$this->discardedTraitInput($body,$param->var->name));
                } else {
                    must(!$value->params,$value,'expected Closure dataset parameter');
                    $bound = $value instanceof E\ArrowFunction ? $this->functionResult($value,$value->expr)
                        : $this->invoke('asClosure($args[0])()',[$this->callback($value)]);
                }
                $this->variables = $saved;
                $resolved = $this->checkedType($type,$bound);
                $this->variables[$param->var->name] = '_dataset_'.$j;
                $this->lines[] = 'let _dataset_'.$j.' = '.$resolved.';';
                continue;
            }
            // PHP widens an integer to float even in a strict call.
            $number = $value instanceof E\UnaryMinus ? $value->expr : $value;
            if (!$this->literalValue($value) || ($type instanceof Identifier &&
                (string)$type==='float' && $number instanceof S\Int_)) {
                must(!$param->byRef && !$param->variadic && !$param->attrGroups,$param,'dataset parameter');
                $raw = $this->value($value);
                // Pest resolves closures returned by dataset factories after setup too.
                if ($value instanceof E\FuncCall && $value->name instanceof Name &&
                    $type instanceof Identifier && in_array((string)$type,['array','bool','string','int','float'],true)) {
                    $raw = $this->invoke('($args[0] instanceof \\Closure ? $args[0]() : $args[0])',[$raw]);
                }
                $resolved = $this->checkedType($type,$raw);
                $this->variables[$param->var->name] = '_dataset_'.$j;
                $this->lines[] = 'let _dataset_'.$j.' = '.$resolved.';';
                continue;
            }
            must(!$param->byRef && !$param->variadic && !$param->attrGroups &&
                $this->literalParameter($type,$value),$param,'parameter coercion');
            $this->variables[$param->var->name] = '_dataset_'.$j;
            $this->browser?->bind($param->var->name,$value);
            $this->lines[] = 'let _dataset_'.$j.' = '.$this->value($value).';';
        }
        $body = $this->capturedReferences($body,$locals);
        $initialized=$sharedCleanup=$cleanupStartup=[];
        foreach (($cleanup[0][0] ?? null)?->getAttribute('sharedFixtures',[]) ?? [] as $name=>$_) {
            must(!isset($this->variables[$name]),$body,'shadowed cleanup capture');
            $slot='_cleanup_'.count($sharedCleanup);
            $sharedCleanup[$name]=$this->variables[$name]=$this->references[$name]=$slot;
            $initialized[$name]=true;
            $cleanupStartup[]="let $slot = Shared::new(Array(vec![]));";
        }
        $initialize=function($name) use (&$initialize,&$initialized,$locals) {
            if (isset($initialized[$name])) return;
            $value=$locals[$name]->expr->expr;
            if ($value instanceof E\ArrowFunction) {
                $params=array_map(static fn($p)=>$p->var->name,$value->params);
                foreach ((new PhpParser\NodeFinder)->findInstanceOf($value->expr,E\Variable::class) as $var) {
                    $key=$var->name;
                    if (is_string($key) && isset($locals[$key]) && !in_array($key,$params,true) &&
                        $locals[$key]->getStartLine()<$locals[$name]->getStartLine()) $initialize($key);
                }
            }
            if ($value instanceof E\Closure) foreach ($value->uses as $dependency) {
                $key=$dependency->var->name;
                must((!$dependency->byRef || isset($this->references[$key])) && isset($locals[$key]) &&
                    $locals[$key]->getStartLine()<$locals[$name]->getStartLine(),$dependency,'fixture dependency');
                $initialize($key);
            }
            $this->statement($locals[$name]);
            $initialized[$name]=true;
        };
        foreach ($body->uses as $use) {
            must(!$use->byRef && isset($locals[$use->var->name]),$use,'unknown or reference capture');
            $initialize($use->var->name);
        }
        $bodyCalls = $this->calls;
        $bodyFailures = $this->explicitFailures;
        if ($exception) $this->lines[] = 'check_exception_body(|| -> Result<()> {';
        $rustChecks = $this->checks-$this->phpChecks;
        $this->swallowedAssertions([$body,...array_merge(...array_values($hooks))]);
        $this->prepareReferences($body->stmts);
        $deferred = [];
        $expecting = null;
        $statements=array_values($this->testStatements($body->stmts));
        foreach ($statements as $position=>$stmt) {
            if (!$cleanup && $this->browser?->visited() && $this->localReportDisk($statements,$position)) continue;
            $op = $stmt instanceof T\Expression ? $stmt->expr : null;
            if ($op instanceof E\MethodCall && $op->var instanceof E\Variable && $op->var->name==='this' &&
                $op->name instanceof Identifier) {
                if (in_array((string)$op->name,['expectException','expectExceptionMessage'],true)) {
                    [$expected] = argsOf($op,1);
                    // The class and the message, one after the other.
                    if ($expecting!==null && $expecting[0]!==(string)$op->name && $expecting[1]===count($this->lines)) {
                        if ($expecting[0]==='expectException') $exception[1] = 'Some('.$this->value($expected).')';
                        else $exception[0] = $this->exceptionSpec($op)[0];
                        must($expecting[1]===count($this->lines),$op,'computed exception expectation');
                        $exception[2] = 2;
                        $expecting = null;
                        continue;
                    }
                    must($exception===null,$op,'multiple exception expectations');
                    $exception = (string)$op->name==='expectException' ? $this->exceptionSpec($op)
                        : ['text("Throwable")','Some('.$this->value($expected).')',1];
                    $this->lines[] = 'check_exception_body(|| -> Result<()> {';
                    $rustChecks = $this->checks-$this->phpChecks;
                    $expecting = [(string)$op->name,count($this->lines)];
                    continue;
                }
            }
            if ($stmt instanceof T\Expression && $op instanceof E\Assign && ($op->var instanceof E\List_ || $op->var instanceof E\Variable)) {
                $stmt = $this->tupleCallbacks($stmt,$body);
            }
            if (($marker=$this->sourceMarker($stmt))!==null) $this->lines[] = $marker;
            $this->caseStatement($stmt);
            $this->rememberNames();
            if (!$stmt instanceof T\Expression || $exception!==null) continue;
            $node = $stmt->expr;
            $verified = false;
            while ($node instanceof E\MethodCall && $node->name instanceof Identifier) {
                if (in_array((string)$node->name,['once','twice','never'],true) && !$node->args) $verified = true;
                $node = $node->var;
            }
            if ($verified && $node instanceof E\StaticCall && $node->class instanceof Name &&
                $node->name instanceof Identifier && (string)$node->name==='shouldReceive' &&
                $this->isFacade($this->name($node->class,true)))
                $deferred[] = $stmt->getStartLine();
        }
        // Mockery verifies these constraints when app.finish() closes the case.
        if ($deferred && $this->checks===$setupChecks) {
            $registered = $this->expectations();
            $this->lines[] = 'assert!(matches!('.$registered.',Int(n) if n >= '.count($deferred).'));';
            $this->recordCheck(count($deferred));
        }
        if ($exception) {
            [$class,$message,$checks] = $exception;
            must(!str_contains($class,'PHPUnit') || $this->checks-$this->phpChecks===$rustChecks,$x,'throws() of an assertion made in Rust');
            $this->lines[] = 'Ok(()) }, '.$class.', '.$message.')?;';
            $this->recordCheck($checks);
        }
        if (!$cleanup) array_splice($this->lines,$projectChecks,0,$this->projectCheck());
        // A log-only smoke test has no assertions in its source. Preserve
        // the database read, logging and failure propagation, reporting zero.
        $diagnostic=$exception===null && count($body->stmts)===1 && $body->stmts[0] instanceof T\Expression &&
            called($body->stmts[0]->expr,['logger']) && count($body->stmts[0]->expr->args)===1 &&
            ($body->stmts[0]->expr->args[0]->value ?? null) instanceof E\MethodCall;
        if (!$diagnostic && $exception===null && count($body->stmts)===1 &&
            ($log=$body->stmts[0]->expr ?? null) instanceof E\MethodCall && $log->name instanceof Identifier &&
            (string)$log->name==='debug' && called($log->var,['logger']) && !$log->var->args &&
            count($log->args)===2 && $log->args[0]->value instanceof S\String_ &&
            $log->args[1]->value instanceof E\MethodCall) $diagnostic=true;
        if ($exception===[] || $diagnostic || $x->getAttribute('skipDiagnostic')) {
            // throwsNoExceptions declares an assertion-free body. Every
            // service call propagates its failure through ? as usual.
            // fail() in a catch is terminal. It cannot register a successful check.
            must($this->calls > $bodyCalls && $this->checks-$setupChecks===$this->explicitFailures-$bodyFailures,
                $x,'expected an assertion-free service call');
            $this->lines[] = 'assert_eq!(_checks.get(), _setup_checks, "unexpected assertion");';
        } else {
            $invoked=$body->stmts;
            foreach ((new PhpParser\NodeFinder)->findInstanceOf($body->stmts,E\FuncCall::class) as $call) {
                if (!$call->name instanceof E\PropertyFetch || !($key=$this->callbackKey($call->name))) continue;
                foreach ($hooks as $setup) foreach ($setup as $stmt) {
                    if ($stmt instanceof T\Expression && $stmt->expr instanceof E\Assign &&
                        $this->callbackKey($stmt->expr->var)===$key && $stmt->expr->expr instanceof E\Closure)
                        array_push($invoked,...$stmt->expr->expr->stmts);
                }
            }
            if ($this->checks===$setupChecks && (new PhpParser\NodeFinder)->findFirst($invoked,
                static fn($node)=>$node instanceof E\MethodCall && $node->name instanceof Identifier &&
                    in_array((string)$node->name,['once','never','shouldNotReceive','twice','times','expects'],true) &&
                    !expectsJsonApi($node))) {
                // Only count expectations actually registered. The adapter verifies them at the end of the session.
                $count = $this->expectations();
                $this->lines[] = 'assert!('.$count.'.check("toBeGreaterThan", &Int(0))?);';
                $this->recordCheck();
            }
            // The body can invoke a closure installed by a setup hook.
            // Its checks are already compiled, but the runtime counter
            // below must still increase after setup.
            $setupCallback = $setupChecks && (new PhpParser\NodeFinder)->findFirst($body->stmts,
                static fn($node)=>$node instanceof E\FuncCall && $node->name instanceof E\PropertyFetch &&
                    $node->name->var instanceof E\Variable && $node->name->var->name==='this' &&
                    $node->name->name instanceof Identifier && str_starts_with((string)$node->name->name,'assert'));
            must($this->checks > $setupChecks || $setupCallback || $this->waitsForPage($body->stmts),$x,'no assertions');
            // Checks inside a branch may not run in every dataset. Mock expectations still count.
            $mocks = (new PhpParser\NodeFinder)->findFirst($invoked,static fn($node)=>$node instanceof E\MethodCall &&
                $node->name instanceof Identifier && in_array((string)$node->name,['shouldReceive','expects'],true) &&
                !expectsJsonApi($node));
            if ($mocks) {
                $this->lines[] = 'if _checks.get() == _setup_checks {';
                $count = $this->expectations();
                $this->lines[] = 'if '.$count.'.check("toBeGreaterThan", &Int(0))? { _checks.set(_checks.get() + 1); } }';
            }
            $this->lines[] = 'if _checks.get() == _setup_checks { without_checks()?; }';
        }
        // Keep the common fixture prologue in the shared runtime. Its repeated
        // source otherwise changes the byte budget and starts extra batches.
        // With afterEach, setup must stay inside the protected body.
        // Only suite source is guaranteed to run under run_batch, which sets
        // CASE. A raw rustc --test binary must send the literal case name.
        $compact = $this->suiteSource && !$cleanup && !$this->browser && $this->calls && !$this->privateTemp;
        if ($cleanup) {
            $main = $this->lines;
            // Keep a page created by beforeEach visible to afterEach. The
            // body future releases its borrow before cleanup starts.
            $setup = $this->browser?->sharedPage() ? array_splice($main,0,$setupEnd) : [];
            $this->lines = $this->variables = [];
            $startup = $cleanupStartup;
            $this->variables=$sharedCleanup;
            if (isset($cleanup[0][0]) && ($snapshot=$cleanup[0][0]->getAttribute('environmentSnapshot'))) {
                $this->privateTemp = true;
                $this->variables[$snapshot->var->name] = '_before_env';
                $this->lines[] = 'let _before_env = '.$this->value($snapshot->expr).';';
                $startup = $this->lines;
                $this->lines = [];
            }
            foreach ($cleanup[0] as $entry) {
                if ($entry instanceof T\Foreach_ && $entry->expr instanceof E\PropertyFetch &&
                    $entry->expr->var instanceof E\Variable && $entry->expr->var->name==='this' &&
                    $entry->expr->name instanceof Identifier && preg_match('/paths$/iD',(string)$entry->expr->name))
                    $this->privateTemp = $this->hasTemporaryFile = true;
            }
            $this->prepareReferences($cleanup[0],$sharedCleanup);
            $this->browser?->scope(cleanup:true);
            if ($this->inFolders) $this->invoke('Project::leave()',[]);
            foreach ($this->testStatements($cleanup[0],setup:true) as $stmt) $this->hookStatement($stmt);
            // The cleanup can call methods that nothing else does.
            $check = $this->projectCheck();
            if ($setup) array_splice($setup,$projectChecks,0,$check); else array_splice($main,$projectChecks,0,$check);
            // Cleanup can be the first part that needs a PHP session.
            $fixture = !$this->browser && ($this->calls || str_starts_with($i,'f'));
            if ($fixture) {
                array_splice($main,$setupEnd,0,['app.before_body()?;']);
                // A setup skip still runs the file's afterEach.
                array_unshift($main,'app.begin_fixture()?;');
            }
            $this->lines = [
                ...$startup,
                ...$setup,
                $this->browser ? 'let outcome = catch_case(async {'
                    : 'let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<()> {',
                ...$main, $this->browser ? 'Ok(()) }).await;' : 'Ok(()) }));',
                ...($fixture ? [
                    'let outcome = outcome.or_else(|payload| raised(payload).map(Err));',
                    'let fixture = app.after_body(&outcome, &['.implode(', ',array_map(fn($slot)=>'&'.$slot,$sharedCleanup)).']);',
                    'let cleanup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<()> {',
                ] : []),
                ...($this->browser?->portable ? ['let cleanup = catch_case(async {', ...$this->lines, 'Ok(()) }).await;'] : $this->lines),
                ...($fixture ? ['Ok(()) }));', 'finish_body(outcome, fixture, cleanup)?;']
                    : ['match outcome { Ok(result) => result?, Err(error) => std::panic::resume_unwind(error) }',
                        // What failed first is what the test says.
                        ...($this->browser?->portable ? ['match cleanup { Ok(result) => result?, Err(error) => std::panic::resume_unwind(error) }'] : [])]),
            ];
        } elseif (!$this->browser && (!$compact || $setupEnd) && ($this->calls || str_starts_with($i,'f'))) {
            array_splice($this->lines,$setupEnd,0,['app.before_body()?;']);
        }
        array_unshift($this->lines,'let _checks = std::rc::Rc::new(std::cell::Cell::new(0usize));');
        $this->lines[] = 'if std::env::var_os("UNIT_REPORT_CHECKS").is_some() { eprintln!("case_'.$i.': {} checks", _checks.get() + ASSERTED.get()); }';
        must(!$this->usesHelperCells || $this->calls,$x,'static helper requires an application');
        if ($this->browser) {
            $this->browser->services=array_flip($this->bindings);
            $rendered=$this->browser->render($this->testTitle($title),$label,$i,$x->getStartLine(),
                $this->lines,$this->checks,$this->calls,$this->fakeDisk,array_map(strval(...),array_flip($this->bindings)));
            $rendered[2] ??= [];
            return $rendered;
        }
        $fixture = $this->calls || str_starts_with($i,'f');
        if ($fixture && !$cleanup && !$compact) array_unshift($this->lines,'app.begin_fixture()?;');
        if ($this->calls && (!$compact || $setupEnd)) $setupLines[] = 'app.before_body()?;';
        if ($compact) {
            array_unshift($this->lines,$setupEnd
                ? 'let mut app = Application::for_setup()?;' : 'let mut app = Application::for_body()?;');
        } elseif ($this->calls) {
            array_unshift($this->lines,$this->privateTemp
                ? 'let mut app = Application::start_isolated("case_'.$i.'")?;' : 'let mut app = Application::start_case("case_'.$i.'")?;');
        } elseif ($fixture) {
            array_unshift($this->lines,'let mut app = MappedFixture::start()?;');
        }
        if ($this->fakeDisk || $this->testingLinks) {
            // Explicit testing paths and symlinks may be shared where the fakes are not.
            $lock = $this->testingLinks ? 'FAKE_DISK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)' : 'fake_disk_guard()';
            array_unshift($this->lines,'let _disk_guard = '.$lock.';');
        }
        if ($preflight) array_unshift($this->lines,...$preflight);
        $this->lines[] = $fixture ? 'app.finish()' : 'Ok(())';
        $id = 'case_'.$i;
        $attribute = str_starts_with($i,'f') ? '#[cfg_attr(test, test)]' : '#[test]';
        $this->rememberNames();
        $header = $this->browser ? '' : $this->caseHeader($label,$x->getStartLine())."\n";
        $code = "$header$attribute\nfn $id() -> Result<()> {\n    ".implode("\n    ",$this->lines)."\n}";
        return [['name'=>$label,'rust'=>$id,'checks'=>$this->checks,'calls'=>$this->calls,'context'=>$this->context,
            'octaneSandbox'=>$this->calls>0 && !$this->context && !$this->freshApplication &&
                !$this->privateTemp && !$this->testingLinks && !$this->fakeDisk,
            'line'=>$x->getStartLine(),...($this->calls && $this->privateTemp ? ['isolated'=>true] : []),
            ...($this->testingApi && $this->writesFiles([$body,$hooks,$cleanup]) ? ['writes'=>true] : [])],$code,$this->calls ? $setupLines : [],[$this->rustNames,$this->resultHints]];
    }

    public function compile(string $source, ?string $path = null, ?BrowserCompiler $browser = null, ?array $tree = null): array
    {
        $this->browser = $browser;
        $this->sharedFunctions = $this->doubleLoaders = $this->bindings = [];
        $this->nativeFunctions = $this->nativeHelpers = $this->nativeFresh = [];
        $this->objectSites = new SplObjectStorage;
        try {
            [$report,$code] = $this->compileFile($source,'',$path,$tree);
            return [$report,implode("\n",[...array_values($this->sharedFunctions),$code]),...$this->bindingSources()];
        } finally {
            $this->browser = null;
        }
    }

    // One dispatch table for the entire binary. All PHP imports, declarations
    // and dataset labels are still resolved independently for each source.
    public function compileBatch(array $paths, bool $checkOnly = false): array
    {
        $this->sharedFunctions = $this->doubleLoaders = $this->bindings = [];
        $this->nativeFunctions = $this->nativeHelpers = $this->nativeFresh = [];
        $this->objectSites = new SplObjectStorage;
        $summary = ['declared'=>0,'standalone'=>0,'service'=>0,'cases'=>[],'files'=>[]];
        $parts = [];
        foreach (array_values($paths) as $index=>$path) {
            $source = file_get_contents($path);
            if ($source === false) throw new RuntimeException("Cannot read $path");
            [$report,$code] = $this->compileFile($source,"f{$index}_",$path);
            if (!$report['declared'] || $report['review'] ||
                $report['declared'] !== $report['service']+$report['standalone']+count($report['inactive'] ?? [])) {
                if (!$checkOnly) throw new DomainException("Incomplete suite: $path. Review it with unit.php first.");
                $summary['incomplete'][] = ['file'=>$index,'review'=>$report['review']];
            }
            foreach (['declared','standalone','service'] as $key) $summary[$key] += $report[$key];
            foreach ($report['cases'] as $case) {
                // Cases that need a PHP process of their own, by name: a pool gives each one a private slot.
                if ($case['isolated'] ?? false) $summary['isolated'][] = $case['rust'];
                if ($case['writes'] ?? false) $summary['writing'][] = $case['rust'];
                unset($case['isolated'],$case['writes']);
                $summary['cases'][] = ['file'=>$index]+$case;
            }
            foreach ($report['inactive'] ?? [] as $case) $summary['inactive'][] = ['file'=>$index]+$case;
            unset($report['cases'],$report['review'],$report['inactive']);
            if (isset($report['loads'])) $summary['loads'] = [...$summary['loads'] ?? [],...$report['loads']];
            $summary['files'][] = ['path'=>$path]+$report;
            $parts[] = $code;
        }
        return [$summary,implode("\n",[...array_values($this->sharedFunctions),...$parts]),...$this->bindingSources()];
    }

    // Share code only. Every invocation still uses the current Application,
    // registers fresh callbacks and runs inside the original cleanup boundary.
    private static function shareSetup(array &$code, array $groups, string $prefix, array &$readable = []): void
    {
        foreach ($groups as $setup=>$indexes) {
            if (count($indexes)<2) continue;
            $name = 'setup_'.$prefix.array_key_first($indexes);
            $readable[count($code)] = $readable[array_key_first($indexes)] ?? [[],[]];
            $code[] = "fn $name(app: &mut Application, _checks: &std::rc::Rc<std::cell::Cell<usize>>) -> Result<()> {\n".
                $setup."\n    Ok(())\n}";
            foreach ($indexes as $index=>$offset) {
                $code[$index] = substr_replace($code[$index],"    $name(&mut app, &_checks)?;",$offset,strlen($setup));
            }
        }
    }

    private static function collectSetup(array &$groups, int $index, string $body, array $lines): void
    {
        if (!$lines) return;
        $setup = '    '.implode("\n    ",$lines);
        if (strlen($setup)<512) return;
        $offset = strpos($body,$setup."\n    let _setup_checks = body_starts(&_checks);");
        if ($offset===false) return;
        // A setup local read from the test, a dataset or cleanup must stay
        // in scope. _args is local to each callback. Keep tuple datasets inline.
        if (str_contains($setup,'let _args =') || str_contains($setup,'_cleanup_')) return;
        preg_match_all('/\b_\w+/',$setup,$before);
        preg_match_all('/\b_\w+/',substr($body,$offset+strlen($setup)),$after);
        if (array_diff(array_intersect($before[0],$after[0]),['_checks','_args'])) return;
        $groups[$setup][$index] = $offset;
    }

    // test('name', fn () => expect(...)): Pest does not read what the function gives.
    private function arrowTests(array $tree): array
    {
        return (new PhpParser\NodeTraverser(new class extends PhpParser\NodeVisitorAbstract {
            public function enterNode(PhpParser\Node $node) {
                // An architecture test with a body is a test.
                if (called($node,['arch']) && count($node->args)===2 && ($node->args[1]->value ?? null) instanceof PhpParser\Node\FunctionLike)
                    $node->name = new Name('test',$node->name->getAttributes());
                if (!called($node,['it','test']) || count($node->args)!==2 || !$node->args[1] instanceof PhpParser\Node\Arg ||
                    !($fn=$node->args[1]->value) instanceof E\ArrowFunction || $fn->byRef || $fn->attrGroups ||
                    ($fn->returnType && !($fn->returnType instanceof Identifier && (string)$fn->returnType==='mixed'))) return null;
                $node->args[1] = clone $node->args[1];
                $node->args[1]->value = new E\Closure(['static'=>$fn->static,'params'=>$fn->params,'stmts'=>[new T\Expression($fn->expr,$fn->expr->getAttributes())]],$fn->getAttributes());
                return $node;
            }
        }))->traverse($tree);
    }

    // Whether this code, or a helper that it calls, changes files that another process can use.
    private function writesFiles(array $code): bool
    {
        $found = [];
        $read = function (array $code) use (&$read,&$found): void {
            $nodes = [];
            array_walk_recursive($code,static function ($node) use (&$nodes): void { if ($node instanceof PhpParser\Node) $nodes[] = $node; });
            $calls = (new PhpParser\NodeFinder)->find($nodes,static fn($node)=>$node instanceof E\FuncCall || $node instanceof E\MethodCall || $node instanceof E\StaticCall);
            $reads = [];
            foreach ($calls as $node) if (called($node,['file_get_contents','file','is_file','is_dir','file_exists','glob','filesize','hash_file','md5_file']) ||
                ($node instanceof E\StaticCall && $node->name instanceof Identifier && in_array((string)$node->name,['get','json','exists','files','allFiles'],true)))
                foreach ($node->args as $arg) if ($arg instanceof PhpParser\Node\Arg) $reads[spl_object_id($arg->value)] = true;
            foreach ($calls as $node) {
                if ($node instanceof E\FuncCall) {
                    $name = $node->name instanceof Name ? (string)$node->name : '';
                    if (isset($found["$name()"])) continue;
                    $found["$name()"] = true;
                    if (preg_match('/^(?:file_put_contents|unlink|touch|mkdir|rmdir|rename|copy|fopen|symlink)$/i',$name)) $found['file'] = true;
                    elseif (preg_match('/^(?:sys_get_temp_dir|tempnam|tmpfile)$/i',$name)) $found['temporary'] = true;
                    elseif (str_ends_with($name,'_path')) {
                        // Not one that is only read, such as a fixture.
                        unset($found["$name()"]);
                        if (!isset($reads[spl_object_id($node)])) $found['path'] = true;
                    }
                    elseif (($helper=$this->helpers[$name][0] ?? null) instanceof T\Function_) $read([$helper->stmts]);
                    continue;
                }
                $root = $node;
                while ($root instanceof E\MethodCall) $root = $root->var;
                if (!$node->name instanceof Identifier || !$root instanceof E\StaticCall || !$root->class instanceof Name) continue;
                $facade = $root->class->getLast();
                if (!in_array($facade,['File','Storage'],true)) continue;
                if (preg_match('/^(?:put|append|prepend|delete|make|ensure|copy|move|clean|replace)/',(string)$node->name)) $found[$facade==='File' ? 'file' : 'disk'] = true;
                elseif ($facade==='Storage' && in_array((string)$node->name,['fake','persistentFake'],true)) $found['fake'] = true;
            }
        };
        $read($code);
        return isset($found['disk']) && !isset($found['fake']) || isset($found['file']) && (isset($found['path']) || !isset($found['temporary']));
    }

    // Of one test, in bytes, before its cases share what they have in common. rustc needs about 1 GB for each 2 MB.
    private const int MOST_CODE = 8_000_000;

    private function variantsOf($case, array $parents): array
    {
        $this->caseParents = $parents;
        return $this->variants($case);
    }

    private function compileFile(string $source, string $prefix, ?string $path, ?array $tree = null): array
    {
        global $parser;
        $this->sourceHashes = $this->listedSources = $this->lookups = $this->packageNames = $this->calledNames = [];
        $this->loadedFiles = $this->loadedClasses = $this->fileImports = [];
        $this->snapshots = ['',0,0,''];
        $this->sourceText = explode("\n",$source);
        $this->sourcePath = $path;
        $readable = [];
        $whole = $path===null ? '' : (realpath($path) ?: $path);
        $this->applicationRoot = ($at=strrpos($whole,'/tests/'))!==false && is_dir(substr($whole,0,$at).'/app') ?
            substr($whole,0,$at) : $this->applicationRoot;
        $this->namedDoubles = [];
        $this->doubleLoader = null;
        $this->doubleNamespace = '';
        $this->helpers = $this->fixtures;
        $this->constants = $this->fixtureConstants;
        $this->datasets = $this->sharedDatasets;
        $this->imports = $this->required = [];
        $this->strict = $this->namespaced = false;
        // A test that changes a token needs PHP's object.
        $this->readsTokens = str_contains($source,'PhpToken') && !preg_match('/->(?:id|text|line|pos)\s*(?:[.+-]?=(?![=>])|\+\+|--)/',$source);
        $tree ??= $this->sourceTree($source,$path);
        $inventory = new PestInventory;
        (new PhpParser\NodeTraverser($inventory))->traverse($tree);
        $report = ['sha256'=>hash('sha256',$source),'declared'=>count($inventory->declarations),
            'standalone'=>0,'service'=>0,'cases'=>[],'review'=>[]];
        if ($this->fixtureHashes) $report['helper_sha256'] = $this->fixtureHashes;
        $code = [];
        try {
            $cases = $preload = [];
            $flat = [];
            foreach ($tree as $entry) {
                if ($entry instanceof T\Namespace_) {
                    must(!$this->namespaced && $entry->name && ($this->testingApi || $entry->name->getFirst()==='Tests'),$entry,'unsupported namespace');
                    $this->namespaced = true;
                    $this->doubleNamespace = (string)$entry->name;
                    array_push($flat,...$entry->stmts);
                } else $flat[] = $entry;
            }
            if ($this->testingApi && ($tests=$this->classTests($flat,$report['review']))!==$flat) {
                $flat = $tests;
                $report['phpunit'] = true;
                // Those of the class, with the ones that stay in review.
                $report['declared'] = count($report['review'])+count(array_filter($flat,static fn($stmt)=>$stmt instanceof T\Expression));
            }
            $tree = $this->enumFileRows($this->localTestTraits($this->lowerLaravelImports($this->arrowTests($flat))));
            if (!$this->namespaced) $tree = array_map($this->unwrapGuardedHelper(...),$tree);
            foreach (pestDeclarations($this->registrationGroups($this->runtimeRows($this->environmentCleanup($this->conditionalGroups($tree)))),[],true,constant:$this->capturedFixture(...)) as [$stmt,$parents,$locals,$hooks,$cleanup]) {
                if ($stmt instanceof T\Declare_ && $stmt->stmts === null && count($stmt->declares)===1 &&
                    (string)$stmt->declares[0]->key==='strict_types' && $stmt->declares[0]->value instanceof S\Int_) {
                    $this->strict = $stmt->declares[0]->value->value===1;
                    continue;
                }
                if ($stmt instanceof T\Const_) {
                    foreach ($stmt->consts as $constant) {
                        $name = (string)$constant->name;
                        must(!isset($this->constants[$name]) && $this->constantValue($constant->value),$stmt,'complex constant');
                        $this->constants[$name] = $constant->value;
                    }
                    continue;
                }
                if ($this->ownFile && $stmt instanceof T\ClassLike && $stmt->name) {
                    $this->loadedClasses[strtolower($name=($this->doubleNamespace!=='' ? $this->doubleNamespace.'\\' : '').$stmt->name)] = [$name,''];
                    continue;
                }
                if ($stmt instanceof T\Class_ && $stmt->name) {
                    $key = strtolower((string)$stmt->name);
                    must(!isset($this->namedDoubles[$key]),$stmt,'duplicate named double');
                    $this->namedDoubles[$key] = $stmt;
                    continue;
                }
                if ($stmt instanceof T\Function_) {
                    must(!in_array(strtolower((string)$stmt->name),['expect','test','it','describe','beforeeach','aftereach','covers','mutates','uses','dataset',...self::FUNCTIONS],true),$stmt,'shadowed function');
                    $name = (string)$stmt->name;
                    must(!isset($this->helpers[$name]),$stmt,'duplicate helper');
                    $this->helpers[$name] = [$stmt,null,$this->strict,'testFile'=>true];
                    continue;
                }
                $x = $stmt instanceof T\Expression ? $stmt->expr : null;
                if ($x instanceof E\Include_ && $x->type===E\Include_::TYPE_REQUIRE_ONCE &&
                    $x->expr instanceof E\BinaryOp\Concat && $x->expr->left instanceof S\String_ &&
                    $x->expr->left->getAttribute('sourceDirectory') && $x->expr->right instanceof S\String_ &&
                    isset($this->declarationFiles[realpath($x->expr->left->value.$x->expr->right->value)])) continue;
                if ($x && !$parents && $this->loadsFile($x)) continue;
                if (called($x,['dataset'])) {
                    $this->registerDataset($x);
                    continue;
                }
                $grouped = false;
                while ($x instanceof E\MethodCall && $x->name instanceof Identifier && (string)$x->name==='group') {
                    foreach (argsOf($x,count($x->args)) as $group) lit($group);
                    $x = $x->var;
                    $grouped = true;
                }
                // pest()->group('slow') names a group for the cases of the file, and nothing else.
                if ($grouped && called($x,['pest']) && !$x->args) continue;
                if (called($x,['uses']) || ($x instanceof E\MethodCall && $x->name instanceof Identifier &&
                    (string)$x->name==='use' && called($x->var,['pest']) && !$x->var->args)) {
                    must($grouped || $x->args,$x,'empty uses');
                    foreach (argsOf($x,count($x->args)) as $arg) {
                        must($arg instanceof E\ClassConstFetch && $arg->class instanceof Name &&
                            $arg->name instanceof Identifier && (string)$arg->name === 'class',$arg,'dynamic uses');
                        $this->required[] = $arg->class;
                    }
                    continue;
                }
                // What the file covers, for the coverage report and for `pest --mutate`: no case runs it.
                if (called($x,['covers','mutates'])) {
                    foreach (argsOf($x,count($x->args)) as $arg) {
                        must($arg instanceof E\ClassConstFetch && $arg->class instanceof Name &&
                            $arg->name instanceof Identifier && (string)$arg->name === 'class',$arg,'dynamic '.$x->name);
                    }
                    continue;
                }
                if (!$parents && called($x,['class_exists']) && ($x->args[0]->value ?? null) instanceof E\ClassConstFetch) {
                    [$type] = argsOf($x,1);
                    must($type->class instanceof Name && $type->name instanceof Identifier && (string)$type->name==='class',
                        $x,'autoload class required');
                    $preload[] = $stmt;
                    continue;
                }
                $base = $x;
                while ($base instanceof E\MethodCall || $base instanceof E\PropertyFetch) $base = $base->var;
                if ($base instanceof E && $this->preserveInactive($base,$x,$parents,$hooks,$locals,$prefix,$report,$code)) continue;
                if (called($base,['arch'])) {
                    $cases[] = [$x,$parents,$locals,$hooks,$cleanup,true];
                    continue;
                }
                if (called($base,['arch','todo'])) {
                    array_push($report['review'],...$this->reviewRows($x,$parents,$hooks,$locals,(string)$base->name));
                    continue;
                }
                if (called($base,['describe']) && $x instanceof E\MethodCall &&
                    $x->name instanceof Identifier && (string)$x->name==='skip') {
                    array_push($report['review'],...$this->reviewRows($x,$parents,$hooks,$locals,'skipped group'));
                    continue;
                }
                // Loading a file registers these hooks, but only the whole case runs them.
                must(!called($base,['beforeAll','afterAll']),$stmt,'Pest class hook');
                // Nothing of it registers a test: PHP ran it when it loaded the file.
                if ($this->ownFile && !called($base,['it','test','describe']) && !(new PhpParser\NodeFinder)->findFirst([$stmt],static fn($node)=>called($node,['it','test','describe','arch','todo']) && $node->args)) continue;
                must(called($base,['it','test']),$stmt,'file setup or helper');
                if ($this->preserveInactive && $x instanceof E\MethodCall && $x->name instanceof Identifier &&
                    (string)$x->name==='skip' && ($x->args[0]->value ?? null) instanceof E\Variable &&
                    is_string($x->args[0]->value->name)) {
                    $fn = $locals[$x->args[0]->value->name]->expr->expr ?? null;
                    if ($fn instanceof E\ArrowFunction && !(new PhpParser\NodeFinder)->findFirstInstanceOf([$fn],E\Variable::class)) {
                        $x = clone $x;
                        $x->args[0] = clone $x->args[0];
                        $x->args[0]->value = $fn;
                    }
                }
                $cases[] = [$x,$parents,$locals,$hooks,$cleanup];
            }
            foreach ($tree as $stmt) {
                if (!$stmt instanceof T\Use_ && !$stmt instanceof T\GroupUse) continue;
                foreach ($stmt->uses as $use) {
                    must(($use->type ?: $stmt->type)===T\Use_::TYPE_NORMAL,$use,'non-class import');
                    $alias = strtolower((string)$use->getAlias());
                    must(!isset($this->imports[$alias]),$use,'duplicate alias');
                    $this->imports[$alias] = ($stmt instanceof T\GroupUse ? $stmt->prefix.'\\':'').$use->name;
                }
            }
            $this->fileImports = $this->imports;
            // A direct call in dataset() runs at registration even if unused.
            // Resolve after indexing all functions, including later declarations.
            foreach ($this->datasets as $key=>$table) {
                if (!$table instanceof E\FuncCall) continue;
                $provider = $this->datasetProvider($table);
                must($provider!==null,$table,'dynamic dataset registration');
                $this->datasetRows($provider);
                $this->datasets[$key] = $provider;
            }
            if ($this->namedDoubles) $this->registerDoubles();
            // Helpers switch import tables. Resolve uses() in the test file's scope.
            foreach ($this->required as $i=>$trait) {
                $this->required[$i] = new Name\FullyQualified(ltrim($this->name($trait,true),'\\'),$trait->getAttributes());
            }
            $this->activateTraits();
            $groups = [];
            foreach ($cases as $i=>[$case,$parents,$locals,$hooks,$cleanup]) {
                $this->rustFirst = true;
                retry:
                $this->datasetLocals = $locals;
                $savedFunctions=$this->sharedFunctions;
                $saved = $this->bindings;
                if ($preload) array_unshift($hooks,$preload);
                try {
                    $generated = [];
                    if ($case instanceof E\MethodCall && $case->name instanceof Identifier &&
                        (string)$case->name==='after') {
                        [$after] = argsOf($case,1);
                        must(!$cleanup && $after instanceof E\Closure && !$after->uses && !$after->params &&
                            !$after->static && !$after->byRef && !$after->attrGroups &&
                            (!$after->returnType || ($after->returnType instanceof Identifier &&
                                (string)$after->returnType==='void')),$case,'local cleanup callback');
                        $cleanup = [$after->stmts];
                        $case = $case->var;
                    }
                    if ($cases[$i][5] ?? false) {
                        must(!$cleanup,$case,'architecture cleanup');
                        must(!$this->browser,$case,'architecture test in browser suite');
                        $generated[] = $this->architectureCase($case,$parents,$prefix.$i,$hooks,$locals);
                    }
                    else foreach ($variants=$this->variantsOf($case,$parents) as $j=>[$node,$dataset,$params,$exception]) {
                        $rowLocals = $locals;
                        foreach ($node->getAttribute('rowLocals',[]) as $name=>$expr) {
                            $rowLocals[$name] = new T\Expression(new E\Assign(new E\Variable($name),$expr));
                        }
                        $id = $prefix.$i.($dataset===null && !$node->hasAttribute('rowLocals') ? '' : '_'.$j);
                        $originalHelpers = $this->helpers;
                        try {
                            $generated[] = $this->compileCase($node,$node->getAttribute('groupParents',$parents),$rowLocals,$hooks,$cleanup,$id,$dataset,$params,$exception);
                            // Each row is a function of its own: hundreds of a long test take minutes and gigabytes of rustc.
                            // Those of a portable file call the functions that they share.
                            if (!$j && $this->testingApi && !$this->browser?->portable && ($size=strlen($generated[0][1])*count($variants))>self::MOST_CODE)
                                throw new DomainException(count($variants).' rows are '.round($size/1_000_000).' MB of Rust');
                        } finally {
                            $this->helpers = $originalHelpers;
                        }
                    }
                    $report[array_filter($generated,static fn($entry)=>$entry[0]['calls']) ? 'service':'standalone']++;
                    foreach ($generated as $entry) {
                        [$row,$body] = $entry;
                        self::collectSetup($groups,count($code),$body,$entry[2] ?? []);
                        $readable[count($code)] = $entry[3] ?? [[],[]];
                        $report['cases'][] = $row;
                        $code[] = $body;
                    }
                } catch (DomainException $error) {
                    $this->sharedFunctions=$savedFunctions;
                    $this->bindings = $saved;
                    // As it was read: before after() and the preloaded classes.
                    if ($this->keepsMore) {
                        $this->keepsMore = false;
                        [$case,$parents,$locals,$hooks,$cleanup] = $cases[$i];
                        goto retry;
                    }
                    if ($this->prefersRust()) {
                        // A loop in Rust does not leave the last value of its variables, and one in PHP does.
                        $this->rustFirst = false;
                        [$case,$parents,$locals,$hooks,$cleanup] = $cases[$i];
                        goto retry;
                    }
                    [$declared,$parents,$locals,$hooks] = $cases[$i];
                    array_push($report['review'],...$this->reviewRows($declared,$parents,$hooks,$locals,$error->getMessage()));
                }
            }
            self::shareSetup($code,$groups,$prefix,$readable);
            if (!$this->browser) foreach ($code as $index=>$body) {
                [$names,$hints] = $readable[$index] ?? [[],[]];
                $code[$index] = $this->readableCase($body,$names,$hints);
            }
        } catch (DomainException $error) {
            $report['review'][] = ['reason'=>$error->getMessage()];
        }
        if ($this->sourceHashes) $report['source_sha256'] = $this->sourceHashes;
        if ($this->loadedFiles) $report['loads'] = array_keys($this->loadedFiles);
        if ($this->ownFile && !isset($report['phpunit'])) $report['loads'][] = substr($path,strlen($this->applicationRoot)+1);
        return [$report,implode("\n",$code)];
    }

    private function bindingSources(): array
    {
        $sources = [];
        // Code of strict test files keeps strict_types in strict.php. A batch without any has no strict.php.
        $strict = ($this->nativeFunctions[1] ?? []) || ($this->doubleLoaders[1] ?? []);
        foreach ($this->bindings as $symbol=>$id) if ((int)$symbol[0] === 1) $strict = true;
        foreach ([0,1] as $mode) {
            if ($mode && !$strict) {
                $sources[] = '';
                continue;
            }
            $fn = $mode ? 'invokeStrict' : 'invokeService';
            $header = $mode ? '' : ($strict ? "require __DIR__.'/strict.php';\n" : '').
                ($this->browserPage ? "require_once __DIR__.'/page.php';\nBrowserPage::\$settings = ".var_export($this->browserSettings,true).";\n" : '').
                // The adapter answers the test as PHP loads it.
                (array_any(array_keys($this->bindings),static fn($symbol)=>preg_match('/^[01](?:Project::(?:check|method|address|enter|leave)\(|\(Project::)/',$symbol)===1) ? "require_once __DIR__.'/project.php';\n" : '').
                "require __DIR__.'/adapter.php';\n";
            $loaders = implode("\n",$this->doubleLoaders[$mode] ?? []);
            $scope = $loaders ? "$loaders\nnamespace PestRustUnit {" : "namespace PestRustUnit;";
            $bindings = "<?php\ndeclare(strict_types=$mode);\n$scope\n".$header;
            $inTest = array_any(array_keys($this->bindings),static fn($symbol)=>(int)$symbol[0]===$mode && str_contains($symbol,'context()'));
            $parameters = 'int $id,#[\SensitiveParameter] array $args';
            $bindings .= "function $fn($parameters): mixed {\n    return ".($inTest ? "inTest(static fn($parameters): mixed => " : '')."match (\$id) {\n";
            foreach ($this->bindings as $symbol=>$id) {
                if ((int)$symbol[0] === $mode) $bindings .= "        $id => ".($this->browser && !$this->browser->portable || $this->browserPage ? RustData::binding(substr($symbol,1),(bool)$mode) : substr($symbol,1)).",\n";
            }
            $default = $mode || !$strict ? "throw new \\RuntimeException('Unknown service')" : 'invokeStrict($id,$args)';
            $sources[] = $bindings."        default => $default,\n    }".($inTest ? ')($id,$args)' : '').";\n}\n".
                implode("\n",$this->nativeFunctions[$mode] ?? []).($loaders ? "}\n" : "\n");
        }
        return $sources;
    }
}

