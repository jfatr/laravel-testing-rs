<?php
namespace App\Providers;

use App\Domain\Shipping\Parcel;
use App\Models\Billing\Invoice;
use App\Models\User;
use Illuminate\Database\Eloquent\Relations\Relation;
use Illuminate\Database\Events\ConnectionEstablished;
use Illuminate\Support\Facades\Event;
use Illuminate\Support\ServiceProvider;

final class AppServiceProvider extends ServiceProvider
{
    public function boot(): void
    {
        // Numbers for names, which PHP keeps as integer keys.
        Relation::morphMap(['1'=>User::class,'2'=>Invoice::class,'3'=>Parcel::class]);
        // SQLite's schemas are the files that a connection attaches.
        Event::listen(ConnectionEstablished::class, static function (ConnectionEstablished $event): void {
            if ($event->connection->getDriverName()==='sqlite' && $event->connectionName==='central') $event->connection->statement("attach database '".env('DB_BILLING')."' as billing");
        });
    }
}
