<?php
// Laravel's own has UTC and no way to change it.
return ['timezone'=>env('APP_TIMEZONE', 'UTC')];
