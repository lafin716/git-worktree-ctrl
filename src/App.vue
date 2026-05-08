<script setup>
import { ref, onMounted, computed } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { convert } from "hangul-romanization";

// State
const folders = ref([]);
const selectedFolder = ref(null);
const worktrees = ref([]);
const newWorktreePath = ref("");
const newWorktreeBranch = ref("");
const newWorktreeBaseBranch = ref("");
const error = ref("");
const loading = ref(false);           // 초기 리스트 로딩용
const addingWorktree = ref(false);    // 워크트리 추가 중
const removingPath = ref(null);       // 삭제 중인 워크트리 경로
const openMenuPath = ref(null);           // 현재 열린 메뉴의 워크트리 경로
const forceDeleteTarget = ref(null);      // 강제 삭제 대상 워크트리
const forceDeleteConfirmInput = ref("");  // 브랜치명 확인 입력
const branchConflictTarget = ref(null);   // 브랜치 충돌 대상
// 구조: { branch, worktreePath, baseBranch, source: 'quick'|'advanced' }

// Quick Add
const quickAddName = ref("");

// Settings Modal
const showSettings = ref(false);
const folderSettings = ref({
  branchFormat: "feature/{name}",
  baseBranch: "origin/develop",
  pathFormat: "../{folder}_{name}",
  idePath: "",
});

// Global Settings
const showGlobalSettings = ref(false);
const globalSettings = ref({
  idePath: "",
});
const pendingOpenPath = ref(null);

// Computed
const selectedFolderName = computed(() => {
  if (!selectedFolder.value) return "";
  return selectedFolder.value.name;
});

const previewBranch = computed(() => {
  if (!quickAddName.value) return "feature/...";
  return folderSettings.value.branchFormat.replace("{name}", quickAddName.value);
});

const previewPath = computed(() => {
  if (!quickAddName.value || !selectedFolder.value) return "../...";
  const safeName = toSafeFolderName(quickAddName.value);
  return folderSettings.value.pathFormat
    .replace("{folder}", selectedFolder.value.name)
    .replace("{name}", safeName);
});

// Load folders on mount
onMounted(async () => {
  await loadFolders();
  await loadGlobalSettings();

  // Close menu when clicking outside
  document.addEventListener('click', () => {
    openMenuPath.value = null;
  });
});

// Folder operations
async function loadFolders() {
  try {
    folders.value = await invoke("list_folders");
  } catch (e) {
    error.value = e;
  }
}

async function addFolder() {
  try {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Git 저장소 선택",
    });

    if (selected) {
      await invoke("add_folder", { path: selected });
      await loadFolders();
      error.value = "";
    }
  } catch (e) {
    error.value = e;
  }
}

async function removeFolder(id) {
  try {
    await invoke("remove_folder", { id });
    if (selectedFolder.value?.id === id) {
      selectedFolder.value = null;
      worktrees.value = [];
    }
    await loadFolders();
    error.value = "";
  } catch (e) {
    error.value = e;
  }
}

async function selectFolder(folder) {
  selectedFolder.value = folder;
  await loadWorktrees();
  await loadFolderSettings();
}

// Worktree operations
async function loadWorktrees() {
  if (!selectedFolder.value) return;

  loading.value = true;
  try {
    worktrees.value = await invoke("list_worktrees", {
      folderPath: selectedFolder.value.path,
    });
    error.value = "";
  } catch (e) {
    error.value = e;
    worktrees.value = [];
  } finally {
    loading.value = false;
  }
}

async function addWorktree() {
  if (!selectedFolder.value || !newWorktreePath.value || !newWorktreeBranch.value) {
    error.value = "경로와 브랜치를 모두 입력하세요";
    return;
  }

  // 기준 브랜치가 있는 경우에만 브랜치 존재 여부 확인
  // (기준 브랜치가 없으면 기존 브랜치를 사용하려는 의도)
  if (newWorktreeBaseBranch.value) {
    try {
      const exists = await invoke("check_branch_exists", {
        folderPath: selectedFolder.value.path,
        branch: newWorktreeBranch.value,
      });

      if (exists) {
        // 브랜치가 이미 존재하면 충돌 모달 표시
        branchConflictTarget.value = {
          branch: newWorktreeBranch.value,
          worktreePath: newWorktreePath.value,
          baseBranch: newWorktreeBaseBranch.value,
          source: 'advanced',
        };
        return;
      }
    } catch (e) {
      error.value = e;
      return;
    }
  }

  addingWorktree.value = true;
  try {
    const newWt = await invoke("add_worktree", {
      folderPath: selectedFolder.value.path,
      worktreePath: newWorktreePath.value,
      branch: newWorktreeBranch.value,
      baseBranch: newWorktreeBaseBranch.value || null,
    });
    newWorktreePath.value = "";
    newWorktreeBranch.value = "";
    newWorktreeBaseBranch.value = "";
    if (newWt) {
      worktrees.value.push(newWt);
    } else {
      await loadWorktrees();
    }
    error.value = "";
  } catch (e) {
    error.value = e;
  } finally {
    addingWorktree.value = false;
  }
}

async function removeWorktree(worktreePath) {
  if (!selectedFolder.value) return;

  openMenuPath.value = null;
  removingPath.value = worktreePath;
  try {
    await invoke("remove_worktree", {
      folderPath: selectedFolder.value.path,
      worktreePath,
    });
    worktrees.value = worktrees.value.filter(wt => wt.path !== worktreePath);
    error.value = "";
  } catch (e) {
    error.value = e;
  } finally {
    removingPath.value = null;
  }
}

// Dropdown menu
function toggleMenu(path) {
  openMenuPath.value = openMenuPath.value === path ? null : path;
}

// Force delete modal
function openForceDeleteModal(wt) {
  forceDeleteTarget.value = wt;
  forceDeleteConfirmInput.value = "";
  openMenuPath.value = null;
}

function closeForceDeleteModal() {
  forceDeleteTarget.value = null;
  forceDeleteConfirmInput.value = "";
}

async function confirmForceDelete() {
  if (!selectedFolder.value || !forceDeleteTarget.value) return;

  const targetPath = forceDeleteTarget.value.path;
  removingPath.value = targetPath;
  closeForceDeleteModal();

  try {
    await invoke("force_remove_worktree", {
      folderPath: selectedFolder.value.path,
      worktreePath: targetPath,
    });
    worktrees.value = worktrees.value.filter(wt => wt.path !== targetPath);
    error.value = "";
  } catch (e) {
    error.value = e;
  } finally {
    removingPath.value = null;
  }
}

// Branch conflict modal
function closeBranchConflictModal() {
  branchConflictTarget.value = null;
}

async function handleDeleteAndRecreate() {
  if (!selectedFolder.value || !branchConflictTarget.value) return;

  const { branch, worktreePath, baseBranch } = branchConflictTarget.value;
  closeBranchConflictModal();
  addingWorktree.value = true;

  try {
    // 1. 브랜치 삭제
    await invoke("delete_branch", {
      folderPath: selectedFolder.value.path,
      branch: branch,
    });

    // 2. 워크트리 추가 (새 브랜치 생성)
    await invoke("add_worktree", {
      folderPath: selectedFolder.value.path,
      worktreePath: worktreePath,
      branch: branch,
      baseBranch: baseBranch,
    });

    quickAddName.value = "";
    newWorktreePath.value = "";
    newWorktreeBranch.value = "";
    newWorktreeBaseBranch.value = "";
    await loadWorktrees();
    error.value = "";
  } catch (e) {
    error.value = e;
  } finally {
    addingWorktree.value = false;
  }
}

async function handleUseExistingBranch() {
  if (!selectedFolder.value || !branchConflictTarget.value) return;

  const { branch, worktreePath } = branchConflictTarget.value;
  closeBranchConflictModal();
  addingWorktree.value = true;

  try {
    // 기존 브랜치로 워크트리 추가 (-b 플래그 없이)
    await invoke("add_worktree", {
      folderPath: selectedFolder.value.path,
      worktreePath: worktreePath,
      branch: branch,
      baseBranch: null,
    });

    quickAddName.value = "";
    newWorktreePath.value = "";
    newWorktreeBranch.value = "";
    newWorktreeBaseBranch.value = "";
    await loadWorktrees();
    error.value = "";
  } catch (e) {
    error.value = e;
  } finally {
    addingWorktree.value = false;
  }
}

// 빠른추가 입력 필터 - 한글, 영문, 숫자, 하이픈만 허용
function filterQuickAddInput(event) {
  const filtered = event.target.value.replace(/[^가-힣a-zA-Z0-9-]/g, '');
  quickAddName.value = filtered;
}

// Quick Add
async function quickAddWorktree() {
  if (!selectedFolder.value || !quickAddName.value) return;

  const name = quickAddName.value;
  const settings = folderSettings.value;
  const folderName = selectedFolder.value.name;

  const branch = settings.branchFormat.replace("{name}", name);
  const safeName = toSafeFolderName(name);
  const path = settings.pathFormat
    .replace("{folder}", folderName)
    .replace("{name}", safeName);

  try {
    // 브랜치 존재 여부 확인
    const exists = await invoke("check_branch_exists", {
      folderPath: selectedFolder.value.path,
      branch: branch,
    });

    if (exists) {
      // 브랜치가 이미 존재하면 충돌 모달 표시
      branchConflictTarget.value = {
        branch: branch,
        worktreePath: path,
        baseBranch: settings.baseBranch,
        source: 'quick',
      };
      return;
    }
  } catch (e) {
    error.value = e;
    return;
  }

  addingWorktree.value = true;
  try {
    const newWt = await invoke("add_worktree", {
      folderPath: selectedFolder.value.path,
      worktreePath: path,
      branch: branch,
      baseBranch: settings.baseBranch,
    });
    quickAddName.value = "";
    if (newWt) {
      worktrees.value.push(newWt);
    } else {
      await loadWorktrees();
    }
    error.value = "";
  } catch (e) {
    error.value = e;
  } finally {
    addingWorktree.value = false;
  }
}

// Folder Settings
async function loadFolderSettings() {
  if (!selectedFolder.value) return;
  try {
    const settings = await invoke("get_folder_settings", {
      folderId: selectedFolder.value.id,
    });
    folderSettings.value = {
      branchFormat: settings.branch_format,
      baseBranch: settings.base_branch,
      pathFormat: settings.path_format,
      idePath: settings.ide_path || "",
    };
  } catch (e) {
    error.value = e;
  }
}

async function saveFolderSettings() {
  if (!selectedFolder.value) return;
  try {
    await invoke("save_folder_settings", {
      folderId: selectedFolder.value.id,
      branchFormat: folderSettings.value.branchFormat,
      baseBranch: folderSettings.value.baseBranch,
      pathFormat: folderSettings.value.pathFormat,
      idePath: folderSettings.value.idePath || null,
    });
    showSettings.value = false;
    error.value = "";
  } catch (e) {
    error.value = e;
  }
}

// Helper to get branch name from full ref
function getBranchName(branch) {
  if (!branch) return "(분리됨)";
  return branch.replace("refs/heads/", "");
}

// 한글을 로마자로 변환하여 안전한 폴더명 생성
function toSafeFolderName(name) {
  return convert(name)
    .toLowerCase()
    .replace(/\s+/g, '-')
    .replace(/[^a-z0-9-_]/g, '');
}

// Global Settings
async function loadGlobalSettings() {
  try {
    const idePath = await invoke("get_global_setting", { key: "ide_path" });
    globalSettings.value.idePath = idePath || "";
  } catch (e) {
    error.value = e;
  }
}

async function saveGlobalSettings() {
  try {
    await invoke("save_global_setting", {
      key: "ide_path",
      value: globalSettings.value.idePath
    });
    showGlobalSettings.value = false;

    if (pendingOpenPath.value) {
      await doOpenInIde(pendingOpenPath.value);
      pendingOpenPath.value = null;
    }
  } catch (e) {
    error.value = e;
  }
}

async function selectIdeProgram() {
  const selected = await open({
    directory: false,
    multiple: false,
    title: "IDE 실행 파일 선택",
    filters: [{ name: "실행 파일", extensions: ["exe", "com", "bat", "cmd"] }]
  });
  if (selected) {
    globalSettings.value.idePath = selected;
  }
}

async function selectFolderIdeProgram() {
  const selected = await open({
    directory: false,
    multiple: false,
    title: "IDE 실행 파일 선택",
    filters: [{ name: "실행 파일", extensions: ["exe", "com", "bat", "cmd"] }]
  });
  if (selected) {
    folderSettings.value.idePath = selected;
  }
}

async function openInIde(worktreePath) {
  // Priority: folder IDE > global IDE > code command > Open With dialog
  const effectiveIdePath = folderSettings.value.idePath || globalSettings.value.idePath;

  if (effectiveIdePath) {
    await doOpenInIde(worktreePath, effectiveIdePath);
    return;
  }

  // IDE 미설정 시: code 명령어 먼저 시도
  try {
    await invoke("try_open_with_code", { folderPath: worktreePath });
    return; // 성공하면 종료
  } catch {
    // code 명령어 실패 시 프로그램 선택 팝업
    try {
      await invoke("open_with_dialog", { folderPath: worktreePath });
    } catch (e) {
      error.value = e;
    }
  }
}

async function doOpenInIde(worktreePath, idePath) {
  try {
    await invoke("open_in_ide", {
      idePath: idePath,
      folderPath: worktreePath,
    });
  } catch (e) {
    error.value = e;
  }
}
</script>

<template>
  <div class="app">
    <header class="header">
      <h1>Git 워크트리 관리자</h1>
      <button class="btn btn-secondary btn-sm" @click="showGlobalSettings = true">
        설정
      </button>
    </header>

    <div v-if="error" class="error">
      {{ error }}
      <button class="error-close" @click="error = ''">×</button>
    </div>

    <div class="main">
      <!-- Left Panel: Folders -->
      <aside class="sidebar">
        <div class="panel-header">
          <h2>Git 폴더</h2>
          <button class="btn btn-primary btn-sm" @click="addFolder">+ 추가</button>
        </div>

        <ul class="folder-list">
          <li
            v-for="folder in folders"
            :key="folder.id"
            :class="['folder-item', { selected: selectedFolder?.id === folder.id }]"
            @click="selectFolder(folder)"
          >
            <span class="folder-name">{{ folder.name }}</span>
            <button
              class="btn btn-danger btn-xs"
              @click.stop="removeFolder(folder.id)"
              title="폴더 제거"
            >
              ×
            </button>
          </li>
        </ul>

        <div v-if="folders.length === 0" class="empty-state">
          등록된 폴더가 없습니다.<br />"+ 추가"를 클릭하여 Git 저장소를 추가하세요.
        </div>
      </aside>

      <!-- Right Panel: Worktrees -->
      <main class="content">
        <div v-if="selectedFolder">
          <div class="panel-header">
            <h2>워크트리: {{ selectedFolderName }}</h2>
            <button class="btn btn-secondary btn-sm" @click="loadWorktrees" :disabled="loading">
              새로고침
            </button>
          </div>

          <!-- Quick Add -->
          <div class="quick-add-form">
            <div class="panel-header">
              <h3>빠른 추가</h3>
              <button class="btn btn-secondary btn-xs" @click="showSettings = true">
                설정
              </button>
            </div>
            <div class="form-row">
              <input
                v-model="quickAddName"
                type="text"
                placeholder="기능명 (예: login)"
                class="input"
                @input="filterQuickAddInput"
                @keyup.enter="quickAddWorktree"
              />
              <button
                class="btn btn-primary"
                @click="quickAddWorktree"
                :disabled="addingWorktree || !quickAddName"
              >
                추가
              </button>
            </div>
            <div class="quick-add-preview">
              브랜치: {{ previewBranch }} / 경로: {{ previewPath }}
            </div>
          </div>

          <div v-if="loading" class="loading">로딩 중...</div>

          <ul v-else class="worktree-list">
            <li
              v-for="wt in worktrees"
              :key="wt.path"
              :class="['worktree-item', { removing: removingPath === wt.path }]"
            >
              <div class="worktree-info">
                <div class="worktree-branch-row">
                  <span class="worktree-branch">{{ getBranchName(wt.branch) }}</span>
                  <span v-if="wt.is_main" class="badge badge-main">main</span>
                </div>
                <span class="worktree-path">{{ wt.path }}</span>
              </div>
              <div class="worktree-actions">
                <button
                  class="btn btn-primary btn-xs"
                  @click="openInIde(wt.path)"
                  title="IDE에서 열기"
                >
                  열기
                </button>

                <!-- 3-dot menu (main이 아닌 경우만) -->
                <div v-if="!wt.is_main" class="dropdown">
                  <button class="btn btn-secondary btn-xs" @click.stop="toggleMenu(wt.path)">⋮</button>
                  <div v-if="openMenuPath === wt.path" class="dropdown-menu">
                    <button @click="removeWorktree(wt.path)">삭제</button>
                    <button class="danger" @click="openForceDeleteModal(wt)">강제 삭제</button>
                  </div>
                </div>

                <span v-if="removingPath === wt.path" class="spinner"></span>
              </div>
            </li>
          </ul>

          <div v-if="addingWorktree" class="adding-spinner">
            <span class="spinner"></span> 워크트리 추가 중...
          </div>

          <div v-if="!loading && worktrees.length === 0" class="empty-state">
            워크트리가 없습니다.
          </div>

          <!-- Add Worktree Form (Advanced) -->
          <div class="add-worktree-form">
            <h3>워크트리 추가 (고급)</h3>
            <div class="form-row">
              <input
                v-model="newWorktreePath"
                type="text"
                placeholder="경로 (예: ../feature-x)"
                class="input"
              />
              <input
                v-model="newWorktreeBranch"
                type="text"
                placeholder="브랜치 (예: feature-x)"
                class="input"
              />
              <input
                v-model="newWorktreeBaseBranch"
                type="text"
                placeholder="기준 브랜치 (선택사항)"
                class="input"
              />
              <button
                class="btn btn-primary"
                @click="addWorktree"
                :disabled="addingWorktree || !newWorktreePath || !newWorktreeBranch"
              >
                추가
              </button>
            </div>
          </div>
        </div>

        <div v-else class="empty-state center">
          왼쪽 패널에서 폴더를 선택하여 워크트리를 확인하세요.
        </div>
      </main>
    </div>

    <!-- Settings Modal -->
    <div v-if="showSettings" class="modal-overlay" @click.self="showSettings = false">
      <div class="modal">
        <div class="modal-header">
          <h3>워크트리 설정</h3>
          <button class="btn-close" @click="showSettings = false">×</button>
        </div>
        <div class="modal-body">
          <div class="form-group">
            <label>브랜치 형식</label>
            <input v-model="folderSettings.branchFormat" class="input" />
            <small>{name}을 플레이스홀더로 사용</small>
          </div>
          <div class="form-group">
            <label>기준 브랜치</label>
            <input v-model="folderSettings.baseBranch" class="input" />
          </div>
          <div class="form-group">
            <label>경로 형식</label>
            <input v-model="folderSettings.pathFormat" class="input" />
            <small>{folder}와 {name}을 플레이스홀더로 사용</small>
          </div>
          <div class="form-group">
            <label>IDE 프로그램 경로</label>
            <div class="form-row">
              <input v-model="folderSettings.idePath" class="input" readonly placeholder="전역 설정 사용" />
              <button class="btn btn-secondary" @click="selectFolderIdeProgram">찾아보기</button>
              <button v-if="folderSettings.idePath" class="btn btn-danger btn-sm" @click="folderSettings.idePath = ''" title="지우기">×</button>
            </div>
            <small>비워두면 전역 IDE 설정 사용</small>
          </div>
        </div>
        <div class="modal-footer">
          <button class="btn btn-secondary" @click="showSettings = false">취소</button>
          <button class="btn btn-primary" @click="saveFolderSettings">저장</button>
        </div>
      </div>
    </div>

    <!-- Global Settings Modal -->
    <div v-if="showGlobalSettings" class="modal-overlay" @click.self="showGlobalSettings = false">
      <div class="modal">
        <div class="modal-header">
          <h3>전역 설정</h3>
          <button class="btn-close" @click="showGlobalSettings = false; pendingOpenPath = null;">×</button>
        </div>
        <div class="modal-body">
          <div class="form-group">
            <label>IDE 프로그램 경로</label>
            <div class="form-row">
              <input v-model="globalSettings.idePath" class="input" readonly />
              <button class="btn btn-secondary" @click="selectIdeProgram">찾아보기</button>
            </div>
            <small>워크트리 폴더를 열 IDE 실행 파일을 선택하세요</small>
          </div>
        </div>
        <div class="modal-footer">
          <button class="btn btn-secondary" @click="showGlobalSettings = false; pendingOpenPath = null;">취소</button>
          <button class="btn btn-primary" @click="saveGlobalSettings" :disabled="!globalSettings.idePath">저장</button>
        </div>
      </div>
    </div>

    <!-- Force Delete Confirmation Modal -->
    <div v-if="forceDeleteTarget" class="modal-overlay" @click.self="closeForceDeleteModal">
      <div class="modal">
        <div class="modal-header">
          <h3>워크트리 강제 삭제</h3>
          <button class="btn-close" @click="closeForceDeleteModal">×</button>
        </div>
        <div class="modal-body">
          <p class="warning-text">이 작업은 되돌릴 수 없습니다!</p>
          <p>확인을 위해 브랜치명을 입력하세요:</p>
          <p class="branch-name">{{ getBranchName(forceDeleteTarget.branch) }}</p>
          <input
            v-model="forceDeleteConfirmInput"
            class="input"
            placeholder="브랜치명 입력"
          />
        </div>
        <div class="modal-footer">
          <button class="btn btn-secondary" @click="closeForceDeleteModal">취소</button>
          <button
            class="btn btn-danger"
            @click="confirmForceDelete"
            :disabled="forceDeleteConfirmInput !== getBranchName(forceDeleteTarget.branch)"
          >
            강제 삭제
          </button>
        </div>
      </div>
    </div>

    <!-- Branch Conflict Modal -->
    <div v-if="branchConflictTarget" class="modal-overlay" @click.self="closeBranchConflictModal">
      <div class="modal">
        <div class="modal-header">
          <h3>브랜치 충돌</h3>
          <button class="btn-close" @click="closeBranchConflictModal">×</button>
        </div>
        <div class="modal-body">
          <p>브랜치가 이미 존재합니다:</p>
          <p class="branch-name">{{ branchConflictTarget.branch }}</p>
          <p class="conflict-description">어떻게 처리하시겠습니까?</p>
        </div>
        <div class="modal-footer conflict-footer">
          <button class="btn btn-secondary" @click="closeBranchConflictModal">취소</button>
          <button class="btn btn-danger" @click="handleDeleteAndRecreate">삭제 후 재생성</button>
          <button class="btn btn-primary" @click="handleUseExistingBranch">기존 브랜치 사용</button>
        </div>
      </div>
    </div>
  </div>
</template>

<style>
* {
  box-sizing: border-box;
  margin: 0;
  padding: 0;
}

:root {
  --bg-primary: #1a1a2e;
  --bg-secondary: #16213e;
  --bg-tertiary: #0f3460;
  --text-primary: #e4e4e7;
  --text-secondary: #a1a1aa;
  --accent: #4f46e5;
  --accent-hover: #4338ca;
  --danger: #ef4444;
  --danger-hover: #dc2626;
  --success: #22c55e;
  --border: #27272a;
  --radius: 8px;
}

body {
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Oxygen, Ubuntu, sans-serif;
  background-color: var(--bg-primary);
  color: var(--text-primary);
  line-height: 1.5;
}

.app {
  display: flex;
  flex-direction: column;
  height: 100vh;
  overflow: hidden;
}

.header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 16px 24px;
  background: var(--bg-secondary);
  border-bottom: 1px solid var(--border);
}

.header h1 {
  font-size: 1.25rem;
  font-weight: 600;
}

.error {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 12px 24px;
  background: rgba(239, 68, 68, 0.1);
  border-bottom: 1px solid var(--danger);
  color: var(--danger);
  font-size: 0.875rem;
}

.error-close {
  background: none;
  border: none;
  color: var(--danger);
  font-size: 1.25rem;
  cursor: pointer;
  padding: 0 8px;
}

.main {
  display: flex;
  flex: 1;
  overflow: hidden;
}

.sidebar {
  width: 280px;
  background: var(--bg-secondary);
  border-right: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.content {
  flex: 1;
  padding: 24px;
  overflow-y: auto;
}

.panel-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 16px;
  border-bottom: 1px solid var(--border);
}

.panel-header h2 {
  font-size: 1rem;
  font-weight: 600;
}

.folder-list {
  list-style: none;
  overflow-y: auto;
  flex: 1;
}

.folder-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 12px 16px;
  cursor: pointer;
  border-bottom: 1px solid var(--border);
  transition: background 0.15s;
}

.folder-item:hover {
  background: var(--bg-tertiary);
}

.folder-item.selected {
  background: var(--bg-tertiary);
  border-left: 3px solid var(--accent);
}

.folder-name {
  font-size: 0.875rem;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.worktree-list {
  list-style: none;
  margin-top: 16px;
}

.worktree-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 16px;
  background: var(--bg-secondary);
  border-radius: var(--radius);
  margin-bottom: 8px;
}

.worktree-info {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.worktree-branch {
  font-weight: 600;
  font-size: 0.9375rem;
}

.worktree-path {
  font-size: 0.75rem;
  color: var(--text-secondary);
  font-family: monospace;
}

.badge {
  display: inline-block;
  padding: 2px 8px;
  border-radius: 4px;
  font-size: 0.6875rem;
  font-weight: 600;
  text-transform: uppercase;
}

.badge-main {
  background: var(--success);
  color: white;
}

.add-worktree-form {
  margin-top: 32px;
  padding: 20px;
  background: var(--bg-secondary);
  border-radius: var(--radius);
}

.add-worktree-form h3 {
  font-size: 0.9375rem;
  font-weight: 600;
  margin-bottom: 16px;
}

.form-row {
  display: flex;
  gap: 12px;
}

.input {
  flex: 1;
  padding: 10px 14px;
  background: var(--bg-tertiary);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  color: var(--text-primary);
  font-size: 0.875rem;
  outline: none;
  transition: border-color 0.15s;
}

.input:focus {
  border-color: var(--accent);
}

.input::placeholder {
  color: var(--text-secondary);
}

.btn {
  padding: 10px 16px;
  border: none;
  border-radius: var(--radius);
  font-size: 0.875rem;
  font-weight: 500;
  cursor: pointer;
  transition: background 0.15s;
  white-space: nowrap;
}

.btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.btn-primary {
  background: var(--accent);
  color: white;
}

.btn-primary:hover:not(:disabled) {
  background: var(--accent-hover);
}

.btn-secondary {
  background: var(--bg-tertiary);
  color: var(--text-primary);
}

.btn-secondary:hover:not(:disabled) {
  background: var(--border);
}

.btn-danger {
  background: var(--danger);
  color: white;
}

.btn-danger:hover:not(:disabled) {
  background: var(--danger-hover);
}

.btn-sm {
  padding: 6px 12px;
  font-size: 0.8125rem;
}

.btn-xs {
  padding: 4px 8px;
  font-size: 0.75rem;
}

.empty-state {
  padding: 24px;
  text-align: center;
  color: var(--text-secondary);
  font-size: 0.875rem;
}

.empty-state.center {
  display: flex;
  align-items: center;
  justify-content: center;
  height: 100%;
}

.loading {
  padding: 24px;
  text-align: center;
  color: var(--text-secondary);
}

.quick-add-form {
  margin-bottom: 24px;
  padding: 16px;
  background: var(--bg-secondary);
  border-radius: var(--radius);
}

.quick-add-form .panel-header {
  padding: 0;
  border-bottom: none;
  margin-bottom: 12px;
}

.quick-add-form .panel-header h3 {
  font-size: 0.9375rem;
  font-weight: 600;
}

.quick-add-preview {
  margin-top: 8px;
  font-size: 0.75rem;
  color: var(--text-secondary);
  font-family: monospace;
}

.modal-overlay {
  position: fixed;
  top: 0;
  left: 0;
  right: 0;
  bottom: 0;
  background: rgba(0, 0, 0, 0.5);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 100;
}

.modal {
  background: var(--bg-secondary);
  border-radius: var(--radius);
  width: 400px;
  max-width: 90%;
}

.modal-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 16px;
  border-bottom: 1px solid var(--border);
}

.modal-header h3 {
  font-size: 1rem;
  font-weight: 600;
}

.modal-body {
  padding: 16px;
}

.modal-footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 16px;
  border-top: 1px solid var(--border);
}

.form-group {
  margin-bottom: 16px;
}

.form-group:last-child {
  margin-bottom: 0;
}

.form-group label {
  display: block;
  margin-bottom: 4px;
  font-size: 0.875rem;
  font-weight: 500;
}

.form-group small {
  display: block;
  margin-top: 4px;
  font-size: 0.75rem;
  color: var(--text-secondary);
}

.btn-close {
  background: none;
  border: none;
  color: var(--text-secondary);
  font-size: 1.5rem;
  cursor: pointer;
  padding: 0;
  line-height: 1;
}

.btn-close:hover {
  color: var(--text-primary);
}

.worktree-branch-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.worktree-actions {
  display: flex;
  gap: 8px;
  align-items: center;
}

.worktree-item.removing {
  opacity: 0.5;
}

.spinner {
  display: inline-block;
  width: 16px;
  height: 16px;
  border: 2px solid var(--border);
  border-top-color: var(--accent);
  border-radius: 50%;
  animation: spin 0.8s linear infinite;
}

@keyframes spin {
  to { transform: rotate(360deg); }
}

.adding-spinner {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 16px;
  color: var(--text-secondary);
  font-size: 0.875rem;
}

.dropdown {
  position: relative;
}

.dropdown-menu {
  position: absolute;
  right: 0;
  top: 100%;
  background: var(--bg-tertiary);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  min-width: 120px;
  z-index: 50;
  overflow: hidden;
}

.dropdown-menu button {
  display: block;
  width: 100%;
  padding: 8px 12px;
  text-align: left;
  background: none;
  border: none;
  color: var(--text-primary);
  cursor: pointer;
  font-size: 0.8125rem;
}

.dropdown-menu button:hover {
  background: var(--bg-secondary);
}

.dropdown-menu button.danger {
  color: var(--danger);
}

.warning-text {
  color: var(--danger);
  font-weight: 600;
  margin-bottom: 12px;
}

.branch-name {
  font-family: monospace;
  background: var(--bg-tertiary);
  padding: 8px 12px;
  border-radius: var(--radius);
  margin: 8px 0;
}

.conflict-description {
  margin-top: 12px;
  color: var(--text-secondary);
}

.conflict-footer {
  flex-wrap: wrap;
  gap: 8px;
}
</style>
