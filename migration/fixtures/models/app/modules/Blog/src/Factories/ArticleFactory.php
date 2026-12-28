<?php
namespace Modules\Blog\Factories;

use App\Models\User;
use Illuminate\Database\Eloquent\Factories\Factory;
use Modules\Blog\Models\Post;

class ArticleFactory extends Factory
{
    protected $model = Post::class;

    public function definition(): array
    {
        return ['author_id'=>User::factory(),'title'=>'A post'];
    }

    public function titled(string $title): static
    {
        return $this->state(['title'=>$title]);
    }
}
