<?php
it('checks Laravel responses', function(){
    $r = Illuminate\Testing\TestResponse::fromBaseResponse(new Symfony\Component\HttpFoundation\JsonResponse(['value'=>4]));
    $r->assertOk()->assertSuccessful()->assertJsonPath('value',4);
    $empty = Illuminate\Testing\TestResponse::fromBaseResponse(new Symfony\Component\HttpFoundation\Response('',204));
    $empty->assertNoContent();
});
