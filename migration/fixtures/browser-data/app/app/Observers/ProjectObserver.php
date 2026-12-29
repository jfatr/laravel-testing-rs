<?php

namespace App\Observers;

use App\Models\Project;

class ProjectObserver
{
    public function creating(Project $project): void
    {
        $project->reference = 'PRJ-'.strtoupper($project->name);
    }

    public function updating(Project $project): void
    {
        $project->reference = 'PRJ-'.strtoupper($project->name);
    }
}
