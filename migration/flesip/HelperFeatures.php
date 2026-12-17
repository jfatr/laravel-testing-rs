<?php
declare(strict_types=1);

final class HelperFeatures
{
    // These support-class helpers define constant flags in the test
    // process before signing in. Do not copy user-scoped resolvers.
    public static function publish(string $directory): void
    {
        // The global-state and scope fixtures opt into the database store
        // before signing in. Reading defaults here would create extra rows.
        if (config('pennant.default')==='database') {
            if (!touch($directory.'/pennant-database')) {
                throw new RuntimeException('Cannot share the fixture feature store');
            }
            return;
        }
        $supported=[
            App\FeatureFlags\Bank\TpvBankOnboarding::class,
            App\FeatureFlags\Report\ReportDashboard::class,
            App\FeatureFlags\Subscription\V0Navigation::class,
            App\FeatureFlags\Expense\HomologatedExpenseDownload::class,
            App\FeatureFlags\Ocr\OcrExpense::class,
            App\FeatureFlags\Tag\UnifiedCategories::class,
        ];
        $flags='';
        foreach (array_intersect($supported,Laravel\Pennant\Feature::defined()) as $name) {
            $value=Laravel\Pennant\Feature::for(null)->value($name);
            if (!is_bool($value)) throw new RuntimeException('Expected a constant feature');
            $flags.=json_encode([$name,$value],JSON_THROW_ON_ERROR)."\n";
        }
        if ($flags!=='' && file_put_contents($directory.'/features.jsonl',
            $flags,FILE_APPEND|LOCK_EX)!==strlen($flags)) throw new RuntimeException('Cannot share test features');
    }
}
