<?php
namespace Database\Factories\Edge;

class ProbeFlatFactory extends ProbeBaseFactory
{
    public function definition(): array
    {
        return [...parent::definition(),'label'=>'ready'];
    }
}
