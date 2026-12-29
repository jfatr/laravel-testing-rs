<?php
namespace App\Concerns;

// As the packages of translations do: a text is the one of the current language.
trait Translates
{
    public function setAttribute($key, $value)
    {
        if (in_array($key, $this->translatable, true) && !is_array($value)) $value = [app()->getLocale()=>$value];
        return parent::setAttribute($key, $value);
    }
}
