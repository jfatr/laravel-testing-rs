document.body.innerHTML = `<style>.new::before{content:"New: "}</style>
  <form id="shop" onsubmit="event.preventDefault(); done.textContent = title.value + ' ' + price.value">
    <label for="title">Title</label><input id="title"><label>Title of the shop <input id="other"></label>
    <label>Price <input id="price" type="number"></label>
    <label for="photo">Photo</label><input id="photo" type="file" hidden onchange="names.textContent = [...this.files].map(file => file.name + ' ' + file.size).join()">
    <button id="save">  Save
      product </button><button type="button" id="saveAll" disabled>Save all</button>
    <button type="button" aria-label="Close &quot;shop&quot;" onclick="done.textContent = 'closed'">x</button>
    <button type="button" hidden>Archive</button><button type="button" class="new" onclick="done.textContent = 'offer'">Offer</button>
  </form><p id="done"></p><p id="names"></p>
  <ul><li><b>Apple</b> <button onclick="this.parentElement.remove()">Remove</button></li><li hidden><b>Pear</b> <button>Remove</button></li>
    <li><b>Apple pie</b> <button onclick="setTimeout(() => this.parentElement.remove(), 100)">Remove</button></li></ul>`; true
