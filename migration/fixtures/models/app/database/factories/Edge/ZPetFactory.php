<?php
namespace Database\Factories\Edge;

use App\Models\Edge\{ABare, AHem, AOwner, ASeam, ASum, Slip, ZPet};
use Illuminate\Database\Eloquent\Factories\Factory;

class ZPetFactory extends Factory
{
    protected $model = ZPet::class;

    public function definition(): array
    {
        return ['kind'=>'plain','label'=>fn (array $attributes) => 'l-'.$attributes['kind']];
    }

    public function loud(): static { return $this->state(['kind'=>'theirs']); }

    // A slip keeps its secret when a definition asks for this state, and not when a test does.
    public function slipped(): static
    {
        $slip = Slip::query()->create(['name'=>'n','secret'=>'s']);
        return $this->state(['slip_id'=>$slip->id]);
    }

    public function renamed(): static
    {
        return $this->afterCreating(function (ZPet $pet): void { $pet->update(['label'=>'renamed']); });
    }

    public function twin(?ZPet $pet = null): static
    {
        $mine = $pet ?? ZPet::factory()->create();
        return $this->state(['slip_id'=>$mine->id])->afterCreating(function (ZPet $pet): void { $pet->update(['label'=>'twin']); });
    }

    // What a closure gives to a name ends with it.
    public function counted(int $n): static
    {
        return $this->state(function (array $attributes) use ($n) { $n = $n + 1; return ['kind'=>'k'.$n]; })
            ->afterCreating(function (ZPet $pet) use ($n): void { $n = $n * 2; $pet->update(['label'=>'n'.$n]); });
    }

    public function apart(int $n): static
    {
        return $this->state(function (array $attributes) { $n = 9; return ['kind'=>'k'.$n]; })
            ->state(function (array $attributes) { $n = 8; return ['label'=>'k'.$n]; })
            ->afterCreating(function (ZPet $pet) use ($n): void { $pet->update(['label'=>$pet->label.$n]); });
    }

    // One text for several closures.
    public function named(string $name): static
    {
        return $this->state(['kind'=>$name])->state(['label'=>$name])
            ->afterCreating(function (ZPet $pet) use ($name): void { $name = $name.'!'; $pet->update(['kind'=>$name]); });
    }

    // What a state gives stays when a later one changes what the definition computes it from.
    public function given(): static { return $this->state(['label'=>'mine'])->state(['kind'=>'late']); }

    // Another row, that comes from outside or is made here.
    public function telling(ZPet $other): static
    {
        return $this->state(function (array $attributes) { $row = 'k'; $fake = 'f'; return ['kind'=>$row.$fake]; })
            ->afterCreating(function (ZPet $pet) use ($other): void {
                $other->update(['label'=>'told']);
                $new = ZPet::factory()->create();
                $new->update(['label'=>'new']);
            });
    }

    public function owned(): static
    {
        return $this->afterCreating(function (ZPet $pet): void { AOwner::factory()->late()->create(['pet_id'=>$pet->id,'second_id'=>$pet->id]); });
    }

    // One object for every closure and every row, in PHP.
    public function counting(ZPet $other): static
    {
        return $this->afterCreating(function (ZPet $pet) use ($other): void { $other->update(['label'=>$other->label.'x']); $pet->update(['label'=>$other->label]); })
            ->afterCreating(function (ZPet $pet) use ($other): void { $pet->update(['kind'=>$pet->label.$other->label]); });
    }

    // Two names that Rust writes the same, and one that is a word of Rust.
    public function naming(ZPet $otherPet): static
    {
        return $this->afterCreating(function (ZPet $other_pet) use ($otherPet): void {
            $otherPet->update(['label'=>'external']);
            $type = ZPet::factory()->create();
            $type->update(['label'=>'typed']);
        });
    }

    public function longer(): static { return $this->afterCreating(function (ZPet $pet): void { $pet->update(['label'=>$pet->label.'x']); }); }

    public function busy(): static { return $this->afterCreating(function (ZPet $pet): void { $pet->update(['kind'=>'busy']); }); }

    public function plain(): static { return $this->afterCreating(function (ZPet $pet): void { $pet->update(['kind'=>'plain']); }); }

    // It takes a row that other states change, under another name.
    public function following(ZPet $leader): static { return $this->afterCreating(function (ZPet $pet) use ($leader): void { $pet->update(['kind'=>$leader->label]); }); }

    public function led(ZPet $first): static { return $this->counting($first)->following($first); }

    public function perhaps(?ZPet $leader = null): static { return $this->afterCreating(function (ZPet $pet) use ($leader): void { $pet->update(['kind'=>$leader?->label ?? 'none']); }); }

    public function leading(ZPet ...$others): static { return $this->afterCreating(function (ZPet $pet) use ($others): void { foreach ($others as $one) { $one->update(['label'=>'all']); } foreach ($others as $one) { $one->update(['kind'=>$one->label]); } }); }

    // What a callback gives to one row, in one array or in several.
    public function sewing(): static
    {
        return $this->afterCreating(function (ZPet $pet): void {
            ABare::factory()->create(['label'=>'12','kind'=>'yen']);
            ABare::factory()->create(['kind'=>'yen','label'=>'12']);
            ABare::factory()->state(['kind'=>'yen'])->create(['label'=>'12']);
            ABare::factory()->state(['label'=>'12'])->create(['kind'=>'yen']);
            ABare::factory()->state(['label'=>'9','kind'=>'yen'])->create(['label'=>'12']);
        });
    }

    // Three that were refused by names that are of something else: a state of another factory, a key inside a value and an array that is unpacked.
    public function trimmed(): static
    {
        return $this->afterCreating(function (ZPet $pet): void {
            ASeam::factory()->state(['label'=>'3'])->beside()->create(['kind'=>'yen']);
            AHem::factory()->edged()->create();
        });
    }

    // Not translated: what the cast of a state writes after the array.
    public function summed(): static { return $this->afterCreating(function (ZPet $pet): void { ASum::factory()->state(['kind'=>'a'])->dear()->create(['pet_id'=>$pet->id,'second_id'=>$pet->id]); }); }

    // Not translated: PHP creates the first label's row, though the second one stays.
    public function twofold(): static { return $this->afterCreating(function (ZPet $pet): void { ABare::factory()->state(['label'=>ZPet::factory()->create()->label])->create(['label'=>'1']); }); }

    // Not translated: what plainly() gives comes after the array.
    public function hemmed(): static { return $this->afterCreating(function (ZPet $pet): void { AHem::factory()->state(['label'=>'9','kind'=>'yen'])->plainly()->create(['born'=>null]); }); }
}
